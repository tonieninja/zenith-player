// „3 dni temu”, „wczoraj” (Intl.RelativeTimeFormat, style short, numeric auto).
use std::cell::Cell;
use std::time::{Duration, Instant};
use zenith_player_lib as zp;

const MIN: i64 = 60_000;
const DAY: i64 = 24 * 60 * MIN;
// kolumny: kod, 6 jednostek „słowa~zero|one|two|few|many|other”, data, miesiąc z rokiem,
// miesiące w dacie, miesiące same, dni od niedzieli
const TABLE: &str = include_str!("intl-table.txt");

fn cell(lang: &str, column: usize) -> &'static str {
    let row = |code: &str| TABLE.lines().find(|l| l.split('\t').next() == Some(code));
    let row = row(lang).or_else(|| row("en")).unwrap_or("");
    row.split('\t').nth(column).unwrap_or("")
}

/// Kategoria liczby całkowitej z Intl.PluralRules: 0 zero, 1 one, 2 two, 3 few, 4 many, 5 other.
fn plural(lang: &str, n: i64) -> usize {
    let million = n != 0 && n % 1_000_000 == 0;
    let few = (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100));
    match (lang, n) {
        ("ja" | "ko" | "zh-CN" | "zh-TW" | "vi" | "id" | "th", _) => 5,
        ("ar", 0..=2) => n as usize,
        ("ar", _) => match n % 100 {
            3..=10 => 3,
            11.. => 4,
            _ => 5,
        },
        ("pl", 1) => 1,
        ("ru" | "uk", _) if n % 10 == 1 && n % 100 != 11 => 1,
        ("pl" | "ru" | "uk", _) => 4 - few as usize,
        ("fr" | "pt-BR" | "hi", 0) | (_, 1) => 1,
        ("cs", 2..=4) => 3,
        ("ro", _) if n == 0 || (1..=19).contains(&(n % 100)) => 3,
        ("fr" | "pt-BR" | "es" | "it", _) if million => 4,
        _ => 5,
    }
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

/// „21 трек”, „3 utwory”, „5 utworów”: liczba utworów odmieniona jak w języku aplikacji.
pub fn tracks_label(n: usize) -> String {
    counted(n, ["pmTracksOne", "pmTracksFew", "pmTracks"])
}

pub fn episodes_label(n: usize) -> String {
    counted(n, ["episodesOne", "episodesFew", "episodesMany"])
}

fn counted(n: usize, [one, few, many]: [&str; 3]) -> String {
    let count = n.to_string();
    match plural(&zp::innertube::native_lang(), n as i64) {
        // napis dla jednego ma w sobie „1”, a rosyjski i ukraiński odmieniają tak też 21
        1 if n > 0 => tr(one).replace('1', &count),
        3 => tr(few).replace("{n}", &count),
        _ => tr(many).replace("{n}", &count),
    }
}

// minute, hour, day, week, month, year
fn format(lang: &str, unit: usize, n: i64) -> String {
    let (words, pats) = cell(lang, 1 + unit).split_once('~').unwrap_or_default();
    let word = words.split(';').filter_map(|w| w.split_once('='));
    if let Some((_, w)) = word.into_iter().find(|(k, _)| k.parse() == Ok(n)) {
        return w.to_string();
    }
    let pats: Vec<&str> = pats.split('|').collect();
    let wanted = [plural(lang, n), 5, 4, 1].map(|i| pats.get(i).copied().unwrap_or(""));
    let p = wanted.into_iter().find(|p| !p.is_empty()).unwrap_or("");
    p.replace("{0}", &n.to_string())
}

fn dated(lang: &str, pattern: usize, y: i32, m: u32, d: u32) -> String {
    let months = cell(lang, pattern + 2).split('|');
    let month = months.into_iter().nth(m.clamp(1, 12) as usize - 1).unwrap_or("");
    let text = cell(lang, pattern).replace("{d}", &d.to_string());
    text.replace("{m}", month).replace("{y}", &y.to_string())
}

/// Intl.DateTimeFormat(lang, { day: 'numeric', month: 'long', year: 'numeric' }); `m` od 1.
pub fn long_date(lang: &str, y: i32, m: u32, d: u32) -> String {
    dated(lang, 7, y, m, d)
}

/// ago: dni liczy po kalendarzu w strefie `offset_s`, a nie co 24 godziny.
pub fn ago_at(at_ms: i64, lang: &str, now_ms: i64, offset_s: i64) -> String {
    let day = |ms: i64| (ms + offset_s * 1000).div_euclid(DAY);
    let days = day(now_ms) - day(at_ms);
    let mins = ((now_ms - at_ms) / MIN).max(0);
    if days <= 0 {
        return if mins < 60 {
            format(lang, 0, mins)
        } else {
            format(lang, 1, mins / 60)
        };
    }
    let (unit, size) = [(5, 365), (4, 30), (3, 7), (2, 1)]
        .into_iter()
        .find(|(_, n)| days >= *n)
        .unwrap_or((2, 1));
    format(lang, unit, days / size)
}

// lista pyta o strefę dla każdego wiersza, a system liczy ją od nowa; po minucie widać już zmianę czasu i podróż
const OFFSET_LIFE: Duration = Duration::from_secs(60);

thread_local! {
    static OFFSET: Cell<Option<(i64, Instant)>> = const { Cell::new(None) };
}

/// Przesunięcie strefy w sekundach.
pub fn local_offset() -> i64 {
    if let Some((v, _)) = OFFSET.get().filter(|(_, at)| at.elapsed() < OFFSET_LIFE) {
        return v;
    }
    let v = zp::local_offset().unwrap_or(0);
    OFFSET.set(Some((v, Instant::now())));
    v
}

/// „X temu” od teraz w języku aplikacji.
pub fn ago(at_ms: i64) -> String {
    let offset = local_offset();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    // za arabską nazwą wykonawcy liczba przeskakiwałaby na drugą stronę, więc napis ma własny kierunek
    format!("\u{2068}{}\u{2069}", ago_at(at_ms, &zp::innertube::native_lang(), now, offset))
}

/// { weekday: 'long' }.
pub fn weekday(y: i32, m: u32, d: u32, lang: &str) -> &'static str {
    // Sakamoto: styczeń i luty liczą się do poprzedniego roku
    let m = m.clamp(1, 12);
    let y = if m < 3 { y - 1 } else { y };
    let shift = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4][m as usize - 1];
    let i = (y + y / 4 - y / 100 + y / 400 + shift + d as i32).rem_euclid(7);
    cell(lang, 11).split('|').nth(i as usize).unwrap_or("")
}

/// Sama nazwa miesiąca od 1 do 12.
pub fn month(lang: &str, m: u32) -> &'static str {
    cell(lang, 10).split('|').nth(m.clamp(1, 12) as usize - 1).unwrap_or("")
}

/// { month: 'long', year: 'numeric' }.
pub fn month_year(y: i32, m: u32, lang: &str) -> String {
    dated(lang, 8, y, m, 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_like_intl_date_time_format() {
        assert_eq!(weekday(2026, 12, 22, "pl"), "wtorek");
        assert_eq!(weekday(2024, 2, 29, "de"), "Donnerstag");
        assert_eq!(weekday(2027, 1, 1, "pt-BR"), "sexta-feira");
        let month = |lang| month_year(2025, 12, lang);
        let all = ["en", "pl", "de", "es", "fr", "it", "pt-BR"].map(month);
        let want = ["December 2025", "grudzień 2025", "Dezember 2025", "diciembre de 2025", "décembre 2025", "dicembre 2025", "dezembro de 2025"];
        assert_eq!(all, want);
    }

    // 13 grudnia 2026, 9:00 czasu lokalnego (tu UTC)
    fn at(d: i64, h: i64) -> i64 {
        (1_797_120_000 + (d - 13) * 86_400 + h * 3600) * 1000
    }

    #[test]
    fn matches_intl_relative_time() {
        let now = at(13, 9);
        assert_eq!(ago_at(at(13, 7), "en", now, 0), "2 hr. ago");
        assert_eq!(ago_at(at(12, 23), "pl", now, 0), "wczoraj");
        assert_eq!(ago_at(at(10, 23), "pl", now, 0), "3 dni temu");
        assert_eq!(ago_at(at(3, 9), "de", now, 0), "letzte Woche");
        // 1 czerwca 2024
        assert_eq!(ago_at(1_717_200_000_000, "fr", now, 0), "il y a 2 a");
        assert_eq!(ago_at(now + 5000, "en", now, 0), "this minute");
        // 23:30 UTC to już 13 grudnia w strefie +1, więc „dziś”, nie „wczoraj”
        assert_eq!(
            ago_at(at(12, 23) + 30 * MIN, "pl", now, 3600),
            "9 godz. temu"
        );
        assert_eq!(ago_at(now - 22 * DAY, "pl", now, 0), "3 tyg. temu");
        assert_eq!(ago_at(now - 5 * 365 * DAY, "pl", now, 0), "5 lat temu");
        assert_eq!(ago_at(now - 2 * DAY, "it", now, 0), "l’altro ieri");
        assert_eq!(ago_at(now - 21 * 365 * DAY, "ru", now, 0), "21 г. назад");
        assert_eq!(ago_at(now - 3 * 365 * DAY, "uk", now, 0), "3 р. тому");
        assert_eq!(ago_at(now - 5 * DAY, "ja", now, 0), "5 日前");
        assert_eq!(ago_at(now - 5 * 365 * DAY, "ru", now, 0), "5 л. назад");
        assert_eq!(ago_at(now - 3 * DAY, "xx", now, 0), "3 days ago");
        assert_eq!(ago_at(now - 3 * 365 * DAY, "cs", now, 0), "před 3 r.");
        assert_eq!(ago_at(now - 5 * 365 * DAY, "cs", now, 0), "před 5 l.");
        assert_eq!(ago_at(now - 19 * 365 * DAY, "ro", now, 0), "acum 19 ani");
        assert_eq!(ago_at(now - 20 * 365 * DAY, "ro", now, 0), "acum 20 de ani");
    }

    #[test]
    fn dates_like_intl() {
        assert_eq!(long_date("en", 2026, 12, 19), "December 19, 2026");
        assert_eq!(long_date("pl", 2026, 12, 19), "19 grudnia 2026");
        assert_eq!(long_date("de", 2026, 3, 1), "1. März 2026");
        assert_eq!(long_date("pt-BR", 2026, 1, 5), "5 de janeiro de 2026");
        assert_eq!(long_date("ja", 2026, 1, 5), "2026年1月5日");
    }

    #[test]
    fn table_covers_every_language() {
        for (code, _) in zp::i18n::languages() {
            assert_eq!(cell(code, 0), code);
            assert_eq!(cell(code, 11).split('|').count(), 7, "{code}");
            assert!([9, 10].iter().all(|c| cell(code, *c).split('|').count() == 12), "{code}");
            for n in 0..130 {
                assert!(!(0..6).any(|u| format(code, u, n).is_empty()), "{code} {n}");
            }
        }
    }
}
