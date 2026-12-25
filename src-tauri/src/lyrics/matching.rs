use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

use super::{js_len, Line, LyricsResult};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Song<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub duration: Option<f64>,
}

pub(crate) fn song<'a>(title: &'a str, artist: &'a str, duration: Option<f64>) -> Song<'a> {
    Song {
        title,
        artist,
        duration,
    }
}

pub(crate) fn normalize(input: &str) -> String {
    // większość tytułów; szukanie we własnych utworach robi to dziesiątki tysięcy razy na literę
    if input.is_ascii() && !input.contains(['(', '[']) {
        let mut out = String::with_capacity(input.len());
        for w in input
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
        {
            out.push_str(if out.is_empty() { "" } else { " " });
            out.extend(w.chars().map(|c| c.to_ascii_lowercase()));
        }
        return out;
    }
    let s: String = input
        .to_lowercase()
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .map(|c| if c == 'ł' || c == 'Ł' { 'l' } else { c })
        .collect();
    let s = re!(r"\([^)]*\)").replace_all(&s, "");
    let s = re!(r"\[[^\]]*\]").replace_all(&s, "");
    // litery każdego pisma: tytuł po japońsku czy cyrylicą nie może znormalizować się do pustego
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn token_overlap(a: &str, b: &str) -> f64 {
    let words = |s: &str| -> HashSet<String> {
        s.split(' ')
            .filter(|w| js_len(w) > 1)
            .map(String::from)
            .collect()
    };
    let (aw, bw) = (words(a), words(b));
    if aw.is_empty() || bw.is_empty() {
        return 0.0;
    }
    let hit = aw.iter().filter(|w| bw.contains(*w)).count();
    hit as f64 / aw.len().max(bw.len()) as f64
}

// 〜, ~, / i „ - ” rozdzielają dwie nazwy tej samej piosenki, np. japońską i angielską
fn title_sep() -> std::sync::Arc<Regex> {
    re!(r"\s*[〜～~/／]\s*|\s+[-–—]\s+")
}

fn version_note(s: &str) -> bool {
    re!(r"(?i)(?-u:\b)(?:mix|remix|edit|version|ver|remaster(?:ed)?|live|acoustic|instrumental|demo|from|feat|ft)(?-u:\b)").is_match(s)
}

// druga nazwa z numerem części albo reprise to inny utwór pod wspólnym tytułem, nie jego drugi zapis
fn other_piece(s: &str) -> bool {
    re!(r"(?-u:\b)(?:part|pt|reprise|intro|outro|interlude)(?-u:\b)").is_match(s)
}

// „Pt. 1” i „Pt. 2” różnią się jednym znakiem, a nawias z numerem znika przy normalizacji
fn part_number(title: &str) -> Option<usize> {
    let t = title.to_lowercase();
    let c = re!(r"(?-u:\b)(?:part|pt|vol|volume|chapter)(?:\.\s*|\s+)(\d+|[ivx]+)(?-u:\b)")
        .captures(&t)?;
    let n = &c[1];
    n.parse().ok().or_else(|| {
        ["i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x"]
            .iter()
            .position(|r| *r == n)
            .map(|i| i + 1)
    })
}

fn bare_title(title: &str) -> String {
    let s = re!(r"\([^)]*\)|\[[^\]]*\]").replace_all(title, " ");
    re!(r"\s+").replace_all(&s, " ").trim().to_string()
}

fn has_word(s: &str) -> bool {
    s.split(|c: char| !c.is_alphabetic())
        .any(|w| w.chars().nth(2).is_some())
}

// dopisek wersji po myślniku to nie druga nazwa, a krótka część zgadzałaby się z byle czym
fn title_names(title: &str) -> Vec<String> {
    title_sep()
        .split(&bare_title(title))
        .map(str::trim)
        .filter(|p| !version_note(p) && has_word(&normalize(p)))
        .map(String::from)
        .collect()
}

/// Zapasowe tytuły do wyszukiwania: bez dopisku wersji i każda z nazw rozdzielonych separatorem.
pub(crate) fn title_variants(title: &str) -> Vec<String> {
    let own = title.trim().to_lowercase();
    let mut out: Vec<String> = Vec::new();
    for v in std::iter::once(bare_title(title)).chain(title_names(title)) {
        if !v.is_empty() && v.to_lowercase() != own && !out.contains(&v) {
            out.push(v);
        }
    }
    out
}

fn words(s: &str) -> usize {
    s.split(' ').filter(|w| !w.is_empty()).count()
}

pub(crate) fn title_similarity(query: &str, cand: &str) -> i32 {
    let t = normalize(query);
    let ct = normalize(cand);
    if t.is_empty() || ct.is_empty() {
        return 0;
    }
    if matches!((part_number(query), part_number(cand)), (Some(a), Some(b)) if a != b) {
        return 0;
    }
    if ct == t {
        return 8;
    }
    if shared_name(query, cand).is_some() {
        return 7;
    }
    if ct.contains(&t) || t.contains(&ct) {
        let shorter = if js_len(&t) < js_len(&ct) { &t } else { &ct };
        return if js_len(shorter) >= 8 || words(shorter) >= 2 {
            4
        } else {
            1
        };
    }
    (token_overlap(&t, &ct) * 5.0).round() as i32
}

// Some(true): zgadza się tylko jedna z nazw, a druga strona ma jeszcze inną
fn shared_name(query: &str, cand: &str) -> Option<bool> {
    let qn: Vec<String> = title_names(query).iter().map(|n| normalize(n)).collect();
    let cn: Vec<String> = title_names(cand).iter().map(|n| normalize(n)).collect();
    let extra: Vec<&String> = qn
        .iter()
        .filter(|n| !cn.contains(n))
        .chain(cn.iter().filter(|n| !qn.contains(n)))
        .collect();
    (qn.iter().any(|n| cn.contains(n)) && !extra.iter().any(|n| other_piece(n)))
        .then_some(!extra.is_empty())
}

pub(crate) fn artist_similarity(query: &str, cand: &str) -> i32 {
    let a = normalize(query);
    let ca = normalize(cand);
    if a.is_empty() || ca.is_empty() {
        return 0;
    }
    if ca == a {
        return 7;
    }
    // całymi słowami: „Eve” to nie „Steve Lacy”, a „Sia” to nie „Asia”
    let (pa, pc) = (format!(" {a} "), format!(" {ca} "));
    if pc.contains(&pa) || pa.contains(&pc) {
        return 4;
    }
    (token_overlap(&a, &ca) * 4.0).round() as i32
}

pub(crate) fn duration_delta(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    let (a, b) = (a?, b?);
    (a.is_finite() && b.is_finite() && a > 0.0 && b > 0.0).then(|| (a - b).abs())
}

fn duration_close(a: Option<f64>, b: Option<f64>, tol: f64) -> bool {
    duration_delta(a, b).is_some_and(|d| d <= tol)
}

const VERSION_TAGS: [&str; 13] = [
    "live",
    "remix",
    "mixed",
    "acoustic",
    "instrumental",
    "karaoke",
    "cover",
    "sped up",
    "slowed",
    "nightcore",
    "demo",
    "orchestral",
    "unplugged",
];

fn version_tags(title: &str) -> Vec<&'static str> {
    static TAGS: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
        VERSION_TAGS
            .iter()
            .map(|t| (*t, super::rx(&format!(r"(?-u:\b){t}(?-u:\b)"))))
            .collect()
    });
    let t: String = title
        .to_lowercase()
        .nfd()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .collect();
    TAGS.iter()
        .filter(|(_, re)| re.is_match(&t))
        .map(|(tag, _)| *tag)
        .collect()
}

fn max_duration(q: Song, c: Song) -> f64 {
    q.duration.unwrap_or(0.0).max(c.duration.unwrap_or(0.0))
}

pub(crate) fn score(q: Song, c: Song) -> i32 {
    let t_score = title_similarity(q.title, c.title);
    let a_score = artist_similarity(q.artist, c.artist);
    let mut s = t_score + a_score;
    let wanted = version_tags(q.title);
    if version_tags(c.title).iter().any(|t| !wanted.contains(t)) {
        s -= 4;
    }
    if let Some(d) = duration_delta(q.duration, c.duration) {
        if d <= 2.0 {
            s += 3;
        } else if d <= 5.0 {
            s += 1;
        } else if d > 8.0 && d / max_duration(q, c) > 0.12 {
            s -= 5;
        }
    }
    if words(&normalize(q.title)) <= 1 && t_score < 8 {
        s -= 2;
    }
    s
}

pub(crate) fn sync_length_fits(sync_len: Option<f64>, duration: Option<f64>) -> bool {
    let (Some(s), Some(d)) = (sync_len, duration) else {
        return true;
    };
    if !s.is_finite() || s <= 0.0 || !d.is_finite() || d <= 0.0 {
        return true;
    }
    (s - d).abs() <= 4f64.max(d * 0.025)
}

// czasy z innego cięcia (radio edit, wersja rozszerzona) rozjeżdżają się przez cały utwór, sam tekst nie
pub(crate) fn synced_duration_fits(query: Option<f64>, cand: Option<f64>) -> bool {
    duration_delta(query, cand).is_none_or(|d| d <= 10.0) || sync_length_fits(cand, query)
}

// napisy filmu bywają tłumaczeniem: to tekst piosenki, gdy większość linijek jest w karcie Tekst
pub(crate) fn captions_match_lyrics(lines: &[Line], lyrics: &str) -> bool {
    let flat = |s: &str| normalize(s).replace(' ', "");
    let all = flat(lyrics);
    let caps: Vec<String> = lines
        .iter()
        .map(|l| flat(&l.text))
        .filter(|c| !c.is_empty())
        .collect();
    if all.is_empty() || caps.is_empty() {
        return false;
    }
    let hit = caps.iter().filter(|c| all.contains(c.as_str())).count();
    hit as f64 / caps.len() as f64 >= 0.5
}

fn min_accept_score(title: &str) -> i32 {
    match words(&normalize(title)) {
        0 | 1 => 10,
        2 => 8,
        _ => 7,
    }
}

pub(crate) fn is_acceptable(q: Song, c: Song, score_in: Option<i32>) -> bool {
    let t_score = title_similarity(q.title, c.title);
    let a_score = artist_similarity(q.artist, c.artist);
    let s = score_in.unwrap_or_else(|| score(q, c));
    if t_score < 3 {
        return false;
    }
    let strong = t_score >= 7 && a_score >= 4;
    let (max_delta, max_ratio) = if strong { (140.0, 0.38) } else { (8.0, 0.12) };
    if let Some(d) = duration_delta(q.duration, c.duration) {
        if d > max_delta && d / max_duration(q, c) > max_ratio {
            return false;
        }
    }
    let dur_ok = duration_close(q.duration, c.duration, 5.0);
    // „Love / Hate” ma wspólną nazwę z „Love”, więc o tym, czy to ten sam utwór, rozstrzyga długość
    let one_name = t_score == 7 && shared_name(q.title, c.title) == Some(true);
    if one_name && duration_delta(q.duration, c.duration).is_some_and(|d| d > 5.0) {
        return false;
    }
    if a_score < 2 && !(t_score >= 7 && dur_ok) {
        return false;
    }
    if t_score < 4 && a_score < 4 {
        return false;
    }
    s >= min_accept_score(q.title)
}

const MAX_ALIGN_LINES: usize = 200;
// po początku linijki, bo jedno źródło skleja dwie linijki w jedną, a drugie je rozdziela
const ALIGN_KEY_CHARS: usize = 10;

// te same linijki w tej samej kolejności (LCS); close to część, którą oba źródła stawiają w ciągu sekundy
pub(crate) fn sync_alignment(a: &[Line], b: &[Line]) -> (f64, f64) {
    let keyed = |lines: &[Line]| -> Vec<(f64, String)> {
        lines
            .iter()
            .map(|l| {
                let k: String = normalize(&l.text)
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .take(ALIGN_KEY_CHARS)
                    .collect();
                (l.time, k)
            })
            .filter(|(_, k)| js_len(k) >= 4)
            .take(MAX_ALIGN_LINES)
            .collect()
    };
    let (ka, kb) = (keyed(a), keyed(b));
    let (n, m) = (ka.len(), kb.len());
    if n == 0 || m == 0 {
        return (0.0, 0.0);
    }
    let w = m + 1;
    let mut dp = vec![0u16; (n + 1) * w];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i * w + j] = if ka[i].1 == kb[j].1 {
                dp[(i + 1) * w + j + 1] + 1
            } else {
                dp[(i + 1) * w + j].max(dp[i * w + j + 1])
            };
        }
    }
    let mut diffs = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if ka[i].1 == kb[j].1 {
            diffs.push(kb[j].0 - ka[i].0);
            i += 1;
            j += 1;
        } else if dp[(i + 1) * w + j] >= dp[i * w + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    if diffs.is_empty() {
        return (0.0, 0.0);
    }
    let close = diffs.iter().filter(|d| d.abs() <= 1.0).count();
    (
        diffs.len() as f64 / n.min(m) as f64,
        close as f64 / diffs.len() as f64,
    )
}

// liczy się każda linijka, nie mediana: inne tempo wersji zgadza się w środku piosenki, a rozjeżdża na brzegach
pub(crate) fn sync_agrees(a: &[Line], b: &[Line]) -> bool {
    let (shared, close) = sync_alignment(a, b);
    shared >= 0.3 && close >= 0.7
}

fn lines_of(h: &LyricsResult) -> &[Line] {
    h.synced.as_deref().unwrap_or(&[])
}

/// Litery spoza alfabetu łacińskiego: kana, kanji, hangul, cyrylica, arabski i reszta.
pub(crate) fn other_script(text: &str) -> bool {
    let latin = |c: char| {
        c <= '\u{24f}'
            || ('\u{1e00}'..='\u{1eff}').contains(&c)
            || ('\u{ff21}'..='\u{ff5a}').contains(&c)
    };
    text.chars().any(|c| c.is_alphabetic() && !latin(c))
}

/// Tekst oryginalny, a nie jego łacińska transkrypcja ani angielska wersja; pojedyncza wstawka to za mało.
pub(crate) fn in_other_script(h: &LyricsResult) -> bool {
    let lines = lines_of(h);
    lines.iter().filter(|l| other_script(&l.text)).count() * 10 > lines.len()
}

/// Indeks zwycięzcy wśród tekstów z czasami.
pub(crate) fn pick_best_synced(
    hits: &[LyricsResult],
    words: bool,
    rank: impl Fn(&str) -> i32,
) -> Option<usize> {
    if hits.is_empty() {
        return None;
    }
    // wygrywa tekst, z którym zgadza się najwięcej źródeł; samotny wyjątek to inna wersja albo romaji
    let votes: Vec<usize> = (0..hits.len())
        .map(|i| {
            (0..hits.len())
                .filter(|&j| j != i && sync_agrees(lines_of(&hits[i]), lines_of(&hits[j])))
                .count()
        })
        .collect();
    let top = *votes.iter().max()?;
    let mut pool: Vec<usize> = (0..hits.len()).filter(|&i| votes[i] == top).collect();
    // różnica 4 punktów to dopisek wersji albo zła długość: wtedy dopasowanie bije kolejność użytkownika
    if let Some(best) = pool.iter().filter_map(|&i| hits[i].match_score).max() {
        pool.retain(|&i| hits[i].match_score.is_none_or(|s| s > best - 4));
    }
    let lines = |i: usize| lines_of(&hits[i]).len().min(90);
    let no_words = |i: usize| words && lines_of(&hits[i]).iter().all(|l| l.words.is_none());
    pool.sort_by(|&a, &b| {
        no_words(a)
            .cmp(&no_words(b))
            .then(rank(&hits[a].provider).cmp(&rank(&hits[b].provider)))
            .then(lines(b).cmp(&lines(a)))
    });
    pool.first().copied()
}

pub(crate) fn should_show_early_plain(res: &LyricsResult) -> bool {
    if res.has_synced() || !res.has_text() || res.provider == "Lyrics.ovh" {
        return false;
    }
    res.provider == "YouTube Music" || res.match_score.is_some_and(|s| s > 0)
}

fn clean_query_title(title: &str, artist: &str) -> String {
    let mut t = title.trim().to_string();
    let a = artist.trim();
    if !a.is_empty() {
        let prefix = format!(r"(?i)^{}\s*[-–—|:]+\s+", regex::escape(a));
        if let Ok(re) = Regex::new(&prefix) {
            t = re.replace(&t, "").into_owned();
        }
    }
    // tylko w nawiasie albo po myślniku na końcu, inaczej „Birthday” straciłoby „hday”
    let t = re!(
        r"(?i)\s*\(\s*(official|lyrics?|video|audio|hd|4k|mv|m/v|visuali[sz]er)(?-u:\b)[^)]*\)"
    )
    .replace_all(&t, "");
    let t = re!(r"(?i)\s+[-–—|]\s*(official|lyrics?|music video|audio|visuali[sz]er)(?-u:\b).*$")
        .replace(&t, "");
    let t = re!(r"\[[^\]]*\]").replace_all(&t, "");
    let t = re!(r"\s{2,}").replace_all(&t, " ");
    let t = t.trim();
    if t.is_empty() {
        title.trim().to_string()
    } else {
        t.to_string()
    }
}

pub(crate) fn search_title(title: &str, artist: &str, smart: bool) -> String {
    if !smart {
        return title.trim().to_string();
    }
    let t = clean_query_title(title, artist);
    let t =
        re!(r"(?i)\s*[(\[]\s*(feat\.?|ft\.?|featuring|with)\s+[^)\]]+[)\]]").replace_all(&t, "");
    // JS miał tu lookahead (?=[)\]]): nawias zamykający łapiemy i oddajemy z powrotem
    let t = re!(r"(?i)\s*[-–,;]?\s+(?:feat\.?|ft\.?|featuring)\s+[^()\[\]]+([)\]])")
        .replace_all(&t, "$1");
    let t = re!(r"(?i)\s+(feat\.?|ft\.?|featuring)\s+[^()\[\]]+$").replace_all(&t, "");
    re!(r"\s{2,}").replace_all(&t, " ").trim().to_string()
}

pub(crate) fn credit_artist(artist: &str) -> String {
    let first = artist.split('•').next().unwrap_or("");
    re!(r"(?i)\s+-\s+(topic|vevo)$")
        .replace(first, "")
        .trim()
        .to_string()
}

fn first_artist(artist: &str) -> &str {
    let s = artist.split('•').next().unwrap_or("");
    let s = s.split(',').next().unwrap_or("");
    s.split('&').next().unwrap_or("").trim()
}

pub(crate) fn search_artist(artist: &str, smart: bool) -> String {
    let a = first_artist(artist);
    if !smart {
        return a.to_string();
    }
    let a = re!(r"(?i)\s*[(\[]\s*(feat\.?|ft\.?|featuring|with)\s+[^)\]]+[)\]]").replace_all(a, "");
    let a = re!(r"(?i)\s+(feat\.?|ft\.?|featuring)\s+.+$").replace_all(&a, "");
    let a = re!(r"(?i)\s+-\s+topic$").replace(&a, "");
    let a = re!(r"(?i)\s+-\s+vevo$").replace(&a, "");
    a.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::line;

    fn ok(q: Song, c: Song) -> bool {
        is_acceptable(q, c, None)
    }

    const LUCKY: Song = Song {
        title: "Get Lucky",
        artist: "Daft Punk",
        duration: None,
    };

    #[test]
    fn rejects_other_songs_and_accepts_the_real_one() {
        let nokia = song("NOKIA", "Drake", None);
        assert!(!ok(LUCKY, nokia));
        assert!(score(LUCKY, nokia) < 8);
        assert!(!ok(LUCKY, song("One More Time", "Daft Punk", None)));
        let around = song("Around the World", "Daft Punk", None);
        assert!(!ok(around, song("Around the World", "Aqua Timez", None)));
        assert!(ok(LUCKY, song("Get Lucky", "Daft Punk", None)));
        assert!(ok(
            LUCKY,
            song("Get Lucky (feat. Pharrell Williams)", "Daft Punk", None)
        ));
    }

    #[test]
    fn matches_titles_outside_the_latin_alphabet() {
        let yoru = song("夜に駆ける", "YOASOBI", Some(261.0));
        assert!(ok(yoru, song("夜に駆ける", "YOASOBI", Some(262.0))));
        assert!(!ok(yoru, song("群青", "YOASOBI", Some(248.0))));
        let kukla = song("Кукла колдуна", "Король и Шут", None);
        assert!(ok(kukla, kukla));
    }

    #[test]
    fn keeps_synced_lyrics_to_the_same_cut() {
        assert!(!synced_duration_fits(Some(199.0), Some(362.0)));
        assert!(!synced_duration_fits(Some(128.0), Some(170.0)));
        assert!(synced_duration_fits(Some(200.0), Some(208.0)));
        assert!(synced_duration_fits(Some(600.0), Some(614.0)));
        assert!(synced_duration_fits(None, Some(300.0)));
    }

    #[test]
    fn sync_length_must_fit_the_cut() {
        assert!(sync_length_fits(Some(248.0), Some(248.0)));
        assert!(sync_length_fits(Some(369.0), Some(370.0)));
        assert!(!sync_length_fits(Some(369.0), Some(248.0)));
        assert!(!sync_length_fits(Some(257.0), Some(276.0)));
        assert!(sync_length_fits(None, Some(248.0)));
    }

    #[test]
    fn captions_count_as_lyrics_only_when_they_agree_with_the_tab() {
        let tab = "하나 둘 셋\n넷 다섯 여섯 일곱\n여덟 아홉";
        let own = [
            line(0.0, "넷 다섯"),
            line(1.0, "여섯 일곱"),
            line(2.0, "(oh)"),
        ];
        let english = [line(0.0, "four five"), line(1.0, "six seven")];
        assert!(captions_match_lyrics(&own, tab));
        assert!(!captions_match_lyrics(&english, tab));
        assert!(!captions_match_lyrics(&[], tab));
    }

    #[test]
    fn duration_vouches_for_an_exact_title_without_artist() {
        assert!(ok(
            song("Around the World", "Daft Punk", Some(429.0)),
            song("Around the World", "", Some(430.0))
        ));
    }

    #[test]
    fn title_variants_drop_the_mix_note_and_split_names() {
        assert_eq!(title_variants("Stay With Me (Club Mix)"), ["Stay With Me"]);
        assert_eq!(
            title_variants("真夜中のドア〜stay with me"),
            ["真夜中のドア", "stay with me"]
        );
        assert_eq!(
            title_variants("Mayonaka no Door / Stay With Me - Club Mix"),
            ["Mayonaka no Door", "Stay With Me"]
        );
        assert_eq!(title_variants("Some Song - Remastered 2011"), ["Some Song"]);
        assert!(title_variants("Get Lucky").is_empty());
    }

    #[test]
    fn one_name_of_a_two_name_title_matches_but_not_a_shared_note() {
        let club = "Mayonaka no Door / Stay With Me (club mix)";
        assert_eq!(title_similarity("Stay With Me (Club Mix)", club), 7);
        assert_eq!(
            title_similarity(
                "真夜中のドア〜stay with me",
                "Mayonaka no Door~stay with me"
            ),
            7
        );
        assert!(
            title_similarity(
                "First Song - Remastered 2011",
                "Other Tune - Remastered 2011"
            ) < 7
        );
        let wall = "Another Brick in the Wall";
        assert!(title_similarity(&format!("{wall} - Part 2"), &format!("{wall} - Part 1")) < 7);
        assert!(title_similarity("Hold On", "Hold On - Reprise") < 7);
    }

    #[test]
    fn numbered_parts_are_different_songs() {
        let x = |t| song(t, "X", Some(200.0));
        assert!(!ok(x("Song Pt. 1"), x("Song Pt. 2")));
        assert!(!ok(x("Song (Part 1)"), x("Song (Part 2)")));
        assert!(!ok(x("Mixtape Vol. 1"), x("Mixtape Vol. II")));
        assert!(ok(x("Song (Part 2)"), x("Song (Pt. II)")));
        assert!(ok(x("Part of Me"), x("Part of Me")));
    }

    #[test]
    fn an_artist_matches_by_whole_words() {
        assert!(artist_similarity("Eve", "Steve Lacy") < 2);
        assert!(artist_similarity("Sia", "Asia") < 2);
        assert_eq!(artist_similarity("Drake", "Drake, Rihanna"), 4);
        assert_eq!(artist_similarity("The Weeknd", "Weeknd"), 4);
    }

    #[test]
    fn one_shared_name_needs_the_same_length() {
        let q = song("Love / Hate", "X", Some(200.0));
        assert!(!ok(q, song("Love", "X", Some(215.0))));
        assert!(ok(q, song("Love", "X", Some(202.0))));
        assert!(ok(
            song("Some Song - Remastered 2011", "X", Some(200.0)),
            song("Some Song", "X", Some(230.0))
        ));
    }

    #[test]
    fn title_and_length_win_when_the_artist_is_in_another_script() {
        let q = song("Stay With Me (Club Mix)", "Miki Matsubara", Some(346.0));
        let cand = |d| {
            song(
                "Mayonaka no Door / Stay With Me (club mix)",
                "松原みき",
                Some(d),
            )
        };
        assert!(ok(q, cand(346.0)));
        assert!(!ok(q, cand(312.0)));
    }

    #[test]
    fn duration_rules() {
        assert!(ok(
            song("Get Lucky (Radio Edit)", "Daft Punk", Some(248.0)),
            song("Get Lucky", "Daft Punk", Some(369.0))
        ));
        assert!(!ok(
            song("Around the World", "Daft Punk", Some(429.0)),
            song("Around the World", "Cover Band", Some(180.0))
        ));
        assert!(ok(
            song("Get Lucky", "Daft Punk", Some(248.0)),
            song("Get Lucky", "Daft Punk", Some(221.0))
        ));
        assert!(!ok(
            song("Get Lucky", "Daft Punk", Some(369.0)),
            song("Get Lucky", "Daft Punk", Some(221.0))
        ));
        let q = song("Get Lucky", "Daft Punk", Some(248.0));
        assert!(!ok(q, song("Get Lucky - Live", "Daft Punk", Some(296.0))));
        assert!(!ok(
            q,
            song(
                "Get Lucky (feat. Pharrell Williams) [Mixed]",
                "Daft Punk",
                Some(162.0)
            )
        ));
    }

    #[test]
    fn polish_diacritics_score_as_plain_letters() {
        let q = song("Wehikuł czasu", "Dżem", None);
        let c = song("Wehikul czasu", "Dzem", None);
        assert!(ok(q, c));
        assert!(score(q, c) >= 15);
    }

    fn timed(shift: f64, words: &[&str]) -> Vec<Line> {
        words
            .iter()
            .enumerate()
            .map(|(i, t)| line(10.0 + i as f64 * 4.0 + shift, t))
            .collect()
    }

    fn hit(provider: &str, score: Option<i32>, synced: Vec<Line>) -> LyricsResult {
        LyricsResult::synced(provider, synced, score)
    }

    const WORDS: [&str; 3] = ["first line here", "second line here", "third line here"];

    fn rank_of(order: &'static [&'static str]) -> impl Fn(&str) -> i32 {
        move |p| order.iter().position(|x| *x == p).map_or(-1, |i| i as i32)
    }

    #[test]
    fn higher_ranked_source_wins_a_tie() {
        let hits = [
            hit("LRCLib", Some(15), timed(0.0, &WORDS)),
            hit("Musixmatch", Some(13), timed(0.1, &WORDS)),
        ];
        assert_eq!(
            pick_best_synced(&hits, true, rank_of(&["Musixmatch", "LRCLib"])),
            Some(1)
        );
        assert_eq!(
            pick_best_synced(&hits, true, |p| -rank_of(&["Musixmatch", "LRCLib"])(p)),
            Some(0)
        );
    }

    #[test]
    fn word_times_beat_the_order_but_not_a_better_match() {
        let rank = rank_of(&["LRCLib", "LyricsPlus"]);
        let mut timed_words = timed(0.1, &WORDS);
        timed_words[0].words = Some(vec![(0.0, 0), (1.0, 5), (1.0, 5), (2.0, 10)]);
        let lrclib = hit("LRCLib", Some(15), timed(0.0, &WORDS));
        let hits = [
            lrclib.clone(),
            hit("LyricsPlus", Some(13), timed_words.clone()),
        ];
        assert_eq!(pick_best_synced(&hits, true, &rank), Some(1));
        assert_eq!(pick_best_synced(&hits, false, &rank), Some(0));
        let hits = [lrclib, hit("LyricsPlus", Some(11), timed_words)];
        assert_eq!(pick_best_synced(&hits, true, &rank), Some(0));
    }

    #[test]
    fn a_clearly_better_match_or_more_votes_beat_the_top_source() {
        let rank = rank_of(&["Musixmatch", "LRCLib", "Boidu"]);
        let lrclib = hit("LRCLib", Some(15), timed(0.0, &WORDS));
        let wrong_cut = hit("Musixmatch", Some(11), timed(0.1, &WORDS));
        let hits = [wrong_cut, lrclib.clone()];
        assert_eq!(
            hits[pick_best_synced(&hits, true, &rank).unwrap()].provider,
            "LRCLib"
        );
        let lonely = hit("Musixmatch", Some(15), timed(0.0, &["a b", "c d", "e f"]));
        let boidu = hit("Boidu", None, timed(0.2, &WORDS));
        let hits = [lonely, lrclib, boidu];
        assert_eq!(
            hits[pick_best_synced(&hits, true, &rank).unwrap()].provider,
            "LRCLib"
        );
    }

    #[test]
    fn the_source_others_disagree_with_loses() {
        let late = hit("LRCLib", Some(15), timed(3.0, &WORDS));
        let other = hit(
            "LRCLib",
            Some(15),
            timed(
                0.0,
                &["alpha beta gamma", "delta epsilon", "zeta eta theta"],
            ),
        );
        let mxm = hit("Musixmatch", Some(15), timed(0.2, &WORDS));
        let boidu = hit("Boidu", None, timed(0.0, &WORDS));
        let none = |_: &str| 0;
        let hits = [late, mxm.clone(), boidu.clone()];
        assert_eq!(
            hits[pick_best_synced(&hits, true, none).unwrap()].provider,
            "Musixmatch"
        );
        let hits = [other, mxm, boidu];
        assert_eq!(
            hits[pick_best_synced(&hits, true, none).unwrap()].provider,
            "Musixmatch"
        );
    }

    #[test]
    fn a_merged_line_lines_up_with_its_split_halves() {
        let merged = [
            line(1.0, "あいうえおかきくけこさし たちつてとなに"),
            line(18.8, "まみむめもやゆよらりるれ わをんがぎぐ"),
        ];
        let split = [
            line(1.0, "あいうえおかきくけこさし"),
            line(7.5, "たちつてとなに"),
            line(18.9, "まみむめもやゆよらりるれ"),
            line(24.4, "わをんがぎぐ"),
        ];
        assert_eq!(sync_alignment(&merged, &split), (1.0, 1.0));
    }

    #[test]
    fn a_drifting_version_does_not_agree() {
        let base: Vec<Line> = (0..20)
            .map(|i| line(10.0 + f64::from(i) * 8.0, &format!("line number {i} here")))
            .collect();
        let drift: Vec<Line> = base
            .iter()
            .enumerate()
            .map(|(i, l)| line(l.time + (i as f64 - 10.0) * 0.25, &l.text))
            .collect();
        assert!(!sync_agrees(&base, &drift));
        let shifted: Vec<Line> = base.iter().map(|l| line(l.time + 0.4, &l.text)).collect();
        assert!(sync_agrees(&base, &shifted));
    }

    #[test]
    fn early_plain_needs_a_verified_source() {
        let ovh = LyricsResult::plain("Lyrics.ovh", "line one".into(), Some(0));
        assert!(!should_show_early_plain(&ovh));
        let mxm = LyricsResult::plain("Musixmatch", "line one".into(), Some(15));
        assert!(should_show_early_plain(&mxm));
        let ytm = LyricsResult::plain("YouTube Music", "line one".into(), None);
        assert!(should_show_early_plain(&ytm));
        let unscored = LyricsResult::plain("Unison", "line one".into(), None);
        assert!(!should_show_early_plain(&unscored));
    }

    #[test]
    fn search_title_drops_credits_but_keeps_version_tags() {
        let t = |s| search_title(s, "", true);
        assert_eq!(
            t("Get Lucky (Radio Edit - feat. Pharrell Williams and Nile Rodgers)"),
            "Get Lucky (Radio Edit)"
        );
        assert_eq!(
            t("Get Lucky (feat. Pharrell Williams and Nile Rodgers)"),
            "Get Lucky"
        );
        assert_eq!(t("Uptown Funk (feat. Bruno Mars)"), "Uptown Funk");
        assert_eq!(t("Stay (with Justin Bieber)"), "Stay");
        assert_eq!(t("Tamagotchi feat. Quebonafide"), "Tamagotchi");
        assert_eq!(
            t("Bohemian Rhapsody (Remastered 2011)"),
            "Bohemian Rhapsody (Remastered 2011)"
        );
        assert_eq!(t("Happy Birthday"), "Happy Birthday");
        assert_eq!(
            search_title("Artist - Song (Official Video) feat. X", "Artist", true),
            "Song"
        );
        assert_eq!(
            search_title("Artist - Song (Official Video)", "Artist", false),
            "Artist - Song (Official Video)"
        );
    }

    #[test]
    fn artist_credit_and_search_artist() {
        assert_eq!(
            credit_artist("Daft Punk, Pharrell Williams & Nile Rodgers • Random Access Memories"),
            "Daft Punk, Pharrell Williams & Nile Rodgers"
        );
        assert_eq!(credit_artist("Queen - Topic"), "Queen");
        assert_eq!(search_artist("Daft Punk - Topic", true), "Daft Punk");
        assert_eq!(
            search_artist("Daft Punk feat. Pharrell Williams", true),
            "Daft Punk"
        );
        assert_eq!(search_artist("Sanah - Topic", true), "Sanah");
        assert_eq!(search_artist("Earth, Wind & Fire", false), "Earth");
    }
}
