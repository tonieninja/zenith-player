//! Kalendarz słuchania, dni tygodnia i rekordy do Podsumowania.
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::HashMap;

/// Dłuższa cisza między utworami kończy sesję.
const BREAK_MS: i64 = 20 * 60_000;

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Rhythm {
    /// Minuty 371 kolejnych dni od poniedziałku; ostatni tydzień to ten, w którym okres się kończy.
    pub days: Vec<(String, u32)>,
    /// Pierwszy i ostatni dzień okresu, bo kalendarz pokazuje też to, co wokół niego.
    pub first: String,
    pub last: String,
    /// Minuty od poniedziałku do niedzieli.
    pub weekdays: Vec<u32>,
    pub session: Option<Best>,
    pub repeat: Option<Best>,
}

/// Rekord: dzień, liczba minut albo odtworzeń i utwór, którego dotyczy.
#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Best {
    pub date: String,
    pub n: u32,
    pub title: String,
}

fn minutes(secs: f64) -> u32 {
    (secs / 60.0).round() as u32
}

// import z Last.fm nie zna czasu słuchania, więc liczy się wtedy długość utworu (jak w recap.rs)
const SECS: &str = "MAX(0, CASE WHEN listened > 0 THEN listened ELSE COALESCE(duration, 0) END)";

fn calendar(c: &Connection, last: &str) -> rusqlite::Result<Vec<(String, u32)>> {
    let sql = format!(
        "WITH RECURSIVE edge(e) AS (SELECT date(?1, 'weekday 0')),
           d(day) AS (SELECT date(e, '-370 days') FROM edge
                      UNION ALL SELECT date(day, '+1 day') FROM d, edge WHERE day < e),
           p(day, s) AS (SELECT date(at / 1000, 'unixepoch', 'localtime'), SUM({SECS}) FROM plays, edge
                         WHERE skipped = 0 AND at >= strftime('%s', date(e, '-370 days'), 'utc') * 1000
                           AND at < strftime('%s', date(e, '+1 day'), 'utc') * 1000 GROUP BY 1)
         SELECT d.day, COALESCE(p.s, 0) FROM d LEFT JOIN p ON p.day = d.day ORDER BY d.day"
    );
    c.prepare(&sql)?
        .query_map([last], |r| Ok((r.get(0)?, minutes(r.get(1)?))))?
        .collect()
}

fn rhythm_in(c: &Connection, from: i64, to: i64) -> rusqlite::Result<Rhythm> {
    let day_of = |at: i64| -> rusqlite::Result<String> {
        c.query_row(
            "SELECT date(?1 / 1000, 'unixepoch', 'localtime')",
            [at],
            |r| r.get(0),
        )
    };
    let last = day_of(to - 1)?;
    let mut out = Rhythm {
        days: calendar(c, &last)?,
        first: day_of(from)?,
        last,
        ..Rhythm::default()
    };
    let mut week = [0f64; 7];
    let mut songs: HashMap<(String, String), (u32, String)> = HashMap::new();
    // początek sesji, jej długość i koniec ostatniego utworu
    let mut now = (String::new(), 0f64, i64::MIN / 2);
    let mut best = (String::new(), 0f64);
    let sql = format!(
        "SELECT at, {SECS}, date(at / 1000, 'unixepoch', 'localtime'),
                (CAST(strftime('%w', at / 1000, 'unixepoch', 'localtime') AS INTEGER) + 6) % 7,
                artist_key || char(31) || title_key, title
         FROM plays WHERE skipped = 0 AND at >= ?1 AND at < ?2 ORDER BY at"
    );
    let mut q = c.prepare(&sql)?;
    let mut rows = q.query(params![from, to])?;
    while let Some(r) = rows.next()? {
        let (at, secs, date): (i64, f64, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
        week[r.get::<_, i64>(3)?.clamp(0, 6) as usize] += secs;
        if at - now.2 > BREAK_MS {
            now = (date.clone(), 0.0, at);
        }
        now.1 += secs;
        // `at` to początek odtworzenia
        now.2 = at + (secs * 1000.0) as i64;
        if now.1 > best.1 {
            best = (now.0.clone(), now.1);
        }
        songs.entry((date, r.get(4)?)).or_insert((0, r.get(5)?)).0 += 1;
    }
    out.weekdays = week.iter().map(|s| minutes(*s)).collect();
    out.session = (best.1 >= 60.0).then(|| Best {
        date: best.0,
        n: minutes(best.1),
        title: String::new(),
    });
    // raz jednego dnia to jeszcze nie rekord; przy remisie wygrywa dawniejszy dzień
    out.repeat = songs
        .into_iter()
        .filter(|(_, (n, _))| *n > 1)
        .max_by(|((ad, ak), (an, _)), ((bd, bk), (bn, _))| {
            an.cmp(bn).then_with(|| bd.cmp(ad)).then_with(|| bk.cmp(ak))
        })
        .map(|((date, _), (n, title))| Best { date, n, title });
    Ok(out)
}

/// Rytm słuchania w okresie [from, to) w milisekundach.
pub fn listening_rhythm(from: i64, to: i64) -> Result<Rhythm, String> {
    crate::db::with_read(|c| rhythm_in(c, from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_calendar_is_53_weeks_and_records_come_from_the_period() {
        const DAY: i64 = 86_400_000;
        // czwartek 2026-01-01, południe UTC
        const NOON: i64 = 1_767_268_800_000;
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        let add = |title: &str, at: i64| {
            c.execute(
                "INSERT INTO plays(video_id,title,artist,listened,at,artist_key,title_key) VALUES('x',?1,'A',300,?2,'a',?1)",
                params![title, at],
            )
            .unwrap();
        };
        add("before", NOON - 3 * DAY);
        for i in 0..3 {
            add("loop", NOON + i * 300_000);
        }
        // przerwa dłuższa niż 20 minut zaczyna nową sesję
        add("later", NOON + 4 * 3_600_000);
        add("friday", NOON + DAY);
        let r = rhythm_in(&c, NOON - DAY, NOON + 2 * DAY).unwrap();
        assert_eq!((r.days.len(), r.last.as_str()), (371, "2026-01-03"));
        assert_eq!(
            (r.days[0].0.as_str(), r.days[370].0.as_str()),
            ("2024-12-30", "2026-01-04")
        );
        let day = |d: &str| r.days.iter().find(|x| x.0 == d).unwrap().1;
        assert_eq!(
            (day("2025-12-29"), day("2026-01-01"), day("2026-01-02")),
            (5, 20, 5)
        );
        assert_eq!(r.weekdays, [0, 0, 0, 20, 5, 0, 0]);
        let best = |n, title: &str| {
            Some(Best {
                date: "2026-01-01".into(),
                n,
                title: title.into(),
            })
        };
        assert_eq!((r.session, r.repeat), (best(15, ""), best(3, "loop")));
        let empty = rhythm_in(&c, NOON + 20 * DAY, NOON + 21 * DAY).unwrap();
        assert!(empty.session.is_none() && empty.repeat.is_none() && empty.days.len() == 371);
    }
}
