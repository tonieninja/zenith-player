// „3 dni temu”, „wczoraj” jak utils/ago.ts (Intl.RelativeTimeFormat, style short, numeric auto).
use std::cell::Cell;
use zenith_player_lib as zp;

struct Unit {
    // słowa zamiast liczby: (ile jednostek temu, napis), np. (1, „wczoraj”)
    words: &'static [(i64, &'static str)],
    // wzorce dla kategorii one, few, many, other; pusty to „other”
    pats: [&'static str; 4],
}

const MIN: i64 = 60_000;
const DAY: i64 = 24 * 60 * MIN;
// minute, hour, day, week, month, year; tabele z Intl
#[rustfmt::skip]
const TABLE: &[(&str, [Unit; 6])] = &[
    ("en", [
        Unit { words: &[(0, "this minute")], pats: ["{0} min. ago", "", "", "{0} min. ago"] },
        Unit { words: &[(0, "this hour")], pats: ["{0} hr. ago", "", "", "{0} hr. ago"] },
        Unit { words: &[(1, "yesterday"), (0, "today")], pats: ["{0} day ago", "", "", "{0} days ago"] },
        Unit { words: &[(1, "last wk."), (0, "this wk.")], pats: ["{0} wk. ago", "", "", "{0} wk. ago"] },
        Unit { words: &[(1, "last mo."), (0, "this mo.")], pats: ["{0} mo. ago", "", "", "{0} mo. ago"] },
        Unit { words: &[(1, "last yr."), (0, "this yr.")], pats: ["{0} yr. ago", "", "", "{0} yr. ago"] },
    ]),
    ("pl", [
        Unit { words: &[(0, "ta minuta")], pats: ["{0} min temu", "{0} min temu", "{0} min temu", ""] },
        Unit { words: &[(0, "ta godzina")], pats: ["{0} godz. temu", "{0} godz. temu", "{0} godz. temu", ""] },
        Unit { words: &[(2, "przedwczoraj"), (1, "wczoraj"), (0, "dzisiaj")], pats: ["{0} dzień temu", "{0} dni temu", "{0} dni temu", ""] },
        Unit { words: &[(1, "w zeszłym tyg."), (0, "w tym tyg.")], pats: ["{0} tydz. temu", "{0} tyg. temu", "{0} tyg. temu", ""] },
        Unit { words: &[(1, "w zeszłym mies."), (0, "w tym mies.")], pats: ["{0} mies. temu", "{0} mies. temu", "{0} mies. temu", ""] },
        Unit { words: &[(1, "w zeszłym roku"), (0, "w tym roku")], pats: ["{0} rok temu", "{0} lata temu", "{0} lat temu", ""] },
    ]),
    ("de", [
        Unit { words: &[(0, "in dieser Minute")], pats: ["vor {0} Min.", "", "", "vor {0} Min."] },
        Unit { words: &[(0, "in dieser Stunde")], pats: ["vor {0} Std.", "", "", "vor {0} Std."] },
        Unit { words: &[(2, "vorgestern"), (1, "gestern"), (0, "heute")], pats: ["vor {0} Tag", "", "", "vor {0} Tagen"] },
        Unit { words: &[(1, "letzte Woche"), (0, "diese Woche")], pats: ["vor {0} Woche", "", "", "vor {0} Wochen"] },
        Unit { words: &[(1, "letzten Monat"), (0, "diesen Monat")], pats: ["vor {0} Monat", "", "", "vor {0} Monaten"] },
        Unit { words: &[(1, "letztes Jahr"), (0, "dieses Jahr")], pats: ["vor {0} Jahr", "", "", "vor {0} Jahren"] },
    ]),
    ("es", [
        Unit { words: &[(0, "este minuto")], pats: ["hace {0} min", "", "", "hace {0} min"] },
        Unit { words: &[(0, "esta hora")], pats: ["hace {0} h", "", "", "hace {0} h"] },
        Unit { words: &[(2, "anteayer"), (1, "ayer"), (0, "hoy")], pats: ["hace {0} d", "", "", "hace {0} d"] },
        Unit { words: &[(1, "sem. ant."), (0, "esta sem.")], pats: ["hace {0} sem.", "", "", "hace {0} sem."] },
        Unit { words: &[(1, "el mes pasado"), (0, "este mes")], pats: ["hace {0} m", "", "", "hace {0} m"] },
        Unit { words: &[(1, "el año pasado"), (0, "este año")], pats: ["hace {0} a", "", "", "hace {0} a"] },
    ]),
    ("fr", [
        Unit { words: &[(0, "cette minute-ci")], pats: ["il y a {0} min", "", "", "il y a {0} min"] },
        Unit { words: &[(0, "cette heure-ci")], pats: ["il y a {0} h", "", "", "il y a {0} h"] },
        Unit { words: &[(2, "avant-hier"), (1, "hier"), (0, "aujourd’hui")], pats: ["il y a {0} j", "", "", "il y a {0} j"] },
        Unit { words: &[(1, "la semaine dernière"), (0, "cette semaine")], pats: ["il y a {0} sem.", "", "", "il y a {0} sem."] },
        Unit { words: &[(1, "le mois dernier"), (0, "ce mois-ci")], pats: ["il y a {0} m.", "", "", "il y a {0} m."] },
        Unit { words: &[(1, "l’an dernier"), (0, "cette année")], pats: ["il y a {0} a", "", "", "il y a {0} a"] },
    ]),
    ("it", [
        Unit { words: &[(0, "questo minuto")], pats: ["{0} min fa", "", "", "{0} min fa"] },
        Unit { words: &[(0, "quest’ora")], pats: ["{0} h fa", "", "", "{0} h fa"] },
        Unit { words: &[(2, "l’altro ieri"), (1, "ieri"), (0, "oggi")], pats: ["{0} g fa", "", "", "{0} gg fa"] },
        Unit { words: &[(1, "sett. scorsa"), (0, "questa sett.")], pats: ["{0} sett. fa", "", "", "{0} sett. fa"] },
        Unit { words: &[(1, "mese scorso"), (0, "questo mese")], pats: ["{0} mese fa", "", "", "{0} mesi fa"] },
        Unit { words: &[(1, "anno scorso"), (0, "quest’anno")], pats: ["{0} anno fa", "", "", "{0} anni fa"] },
    ]),
    ("pt-BR", [
        Unit { words: &[(0, "este minuto")], pats: ["há {0} min.", "", "", "há {0} min."] },
        Unit { words: &[(0, "esta hora")], pats: ["há {0} h", "", "", "há {0} h"] },
        Unit { words: &[(2, "anteontem"), (1, "ontem"), (0, "hoje")], pats: ["há {0} dia", "", "", "há {0} dias"] },
        Unit { words: &[(1, "semana passada"), (0, "esta semana")], pats: ["há {0} sem.", "", "", "há {0} sem."] },
        Unit { words: &[(1, "mês passado"), (0, "este mês")], pats: ["há {0} mês", "", "", "há {0} meses"] },
        Unit { words: &[(1, "ano passado"), (0, "este ano")], pats: ["há {0} ano", "", "", "há {0} anos"] },
    ]),
];

/// Kategoria liczby całkowitej z Intl.PluralRules: 0 one, 1 few, 2 many, 3 other.
fn plural(lang: &str, n: i64) -> usize {
    let million = n != 0 && n % 1_000_000 == 0;
    match lang {
        "pl" if n == 1 => 0,
        "pl" if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) => 1,
        "pl" => 2,
        "fr" | "pt-BR" if n == 0 || n == 1 => 0,
        "es" | "it" if n == 1 => 0,
        "fr" | "pt-BR" | "es" | "it" if million => 2,
        _ if n == 1 => 0,
        _ => 3,
    }
}

fn format(lang: &str, unit: usize, n: i64) -> String {
    let units = &TABLE
        .iter()
        .find(|(l, _)| *l == lang)
        .unwrap_or(&TABLE[0])
        .1;
    let u = &units[unit];
    if let Some((_, w)) = u.words.iter().find(|(k, _)| *k == n) {
        return (*w).to_string();
    }
    let p = u.pats[plural(lang, n)];
    let p = if p.is_empty() { u.pats[3] } else { p };
    let p = if p.is_empty() { u.pats[0] } else { p };
    p.replace("{0}", &n.to_string())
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

thread_local! {
    static OFFSET: Cell<Option<i64>> = const { Cell::new(None) };
}

/// Przesunięcie strefy w sekundach.
// shortcut: strefa czytana raz na uruchomienie, więc zmiana czasu na letni przesuwa granicę dnia o godzinę do restartu
pub fn local_offset() -> i64 {
    OFFSET.with(|o| {
        o.get().unwrap_or_else(|| {
            let v = zp::local_offset().unwrap_or(0);
            o.set(Some(v));
            v
        })
    })
}

/// „X temu” od teraz w języku aplikacji.
pub fn ago(at_ms: i64) -> String {
    let offset = local_offset();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    ago_at(at_ms, &zp::innertube::native_lang(), now, offset)
}

// od niedzieli, jak { weekday: 'long' }
#[rustfmt::skip]
const WEEKDAYS: [(&str, [&str; 7]); 7] = [
    ("en", ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"]),
    ("pl", ["niedziela", "poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota"]),
    ("de", ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"]),
    ("es", ["domingo", "lunes", "martes", "miércoles", "jueves", "viernes", "sábado"]),
    ("fr", ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"]),
    ("it", ["domenica", "lunedì", "martedì", "mercoledì", "giovedì", "venerdì", "sabato"]),
    ("pt-BR", ["domingo", "segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado"]),
];
// miesiąc bez dnia stoi po polsku w mianowniku, a queue::long_date ma dopełniacz
const PL_MONTHS: &str = "styczeń|luty|marzec|kwiecień|maj|czerwiec|lipiec|sierpień|wrzesień|październik|listopad|grudzień";

pub fn weekday(y: i32, m: u32, d: u32, lang: &str) -> &'static str {
    // Sakamoto: styczeń i luty liczą się do poprzedniego roku
    let m = m.clamp(1, 12);
    let y = if m < 3 { y - 1 } else { y };
    let shift = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4][m as usize - 1];
    let i = (y + y / 4 - y / 100 + y / 400 + shift + d as i32).rem_euclid(7);
    WEEKDAYS.iter().find(|w| w.0 == lang).unwrap_or(&WEEKDAYS[0]).1[i as usize]
}

/// { month: 'long', year: 'numeric' }: pełna data bez dnia.
pub fn month_year(y: i32, m: u32, lang: &str) -> String {
    if lang == "pl" {
        return format!("{} {y}", PL_MONTHS.split('|').nth(m.clamp(1, 12) as usize - 1).unwrap_or(""));
    }
    let full = crate::queue::long_date(lang, y, m, 1);
    let bare = ["1. ", "1 de ", "1 "].iter().find_map(|day| full.strip_prefix(day));
    bare.map_or_else(|| full.replace(" 1,", ""), str::to_string)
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

    // te same przypadki co __tests__/ownPlays.test.tsx: 13 grudnia 2026, 9:00 czasu lokalnego (tu UTC)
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
    }
}
