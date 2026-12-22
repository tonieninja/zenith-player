//! Inteligentne playlisty: kolekcja z regułą, a jej lista liczy się przy każdym otwarciu.

use rusqlite::{params, Connection, OptionalExtension, ToSql};
use serde::{Deserialize, Serialize};

use crate::library::LibTrack;

const DAY_MS: i64 = 86_400_000;
// tempo to minuta dźwięku z sieci na utwór, więc jedno sprawdzanie ma mieć widoczny koniec
const MAX_PENDING: usize = 60;
// import z Last.fm nie zna czasu słuchania, więc liczy się wtedy długość utworu
const SECS: &str =
    "CASE WHEN skipped<>0 THEN 0 WHEN listened>0 THEN listened ELSE COALESCE(duration,0) END";

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Pick {
    Most,
    Forgotten,
    Added,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub pick: Pick,
    /// Ile dni wstecz; 0 to bez ograniczenia.
    pub days: u32,
    /// Od (włącznie) i do (bez) uderzeń na minutę.
    pub bpm: Option<(f64, f64)>,
    pub genre: Option<String>,
    pub limit: u32,
    #[serde(default)]
    pub artist: Option<String>,
    /// Lata wydania, oba włącznie.
    #[serde(default)]
    pub years: Option<(u32, u32)>,
    /// Słowo albo kilka słów z tytułu.
    #[serde(default)]
    pub word: Option<String>,
    #[serde(default)]
    pub liked: bool,
    #[serde(default)]
    pub no_skips: bool,
}

/// Polubione spoza ocen w bazie: ulubione z tego komputera i polubione na koncie.
pub fn smart_liked(ids: Vec<String>) -> Result<(), String> {
    crate::db::with(|c| {
        let tx = c.unchecked_transaction()?;
        tx.execute("DELETE FROM liked", [])?;
        for id in &ids {
            tx.execute("INSERT OR IGNORE INTO liked VALUES(?1)", [id])?;
        }
        tx.commit()
    })
}

fn fold(text: &str) -> String {
    use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};
    let plain: String = text.nfd().filter(|c| !is_combining_mark(*c)).collect();
    plain.to_lowercase().replace('ł', "l")
}

/// Całe nazwisko z pola wykonawcy, także gościa („Air feat. Beth”); „Queen” to nie „Queen Latifah”.
fn by_artist(credit: &str, want: &str) -> bool {
    let (credit, want) = (fold(credit), fold(want));
    let main = |a: &str| crate::db::artist_key(a);
    let seps = [
        ",", " & ", " x ", " feat. ", " feat ", " ft. ", " ft ", " • ", " and ", " i ",
    ];
    let mut names = vec![credit.as_str()];
    for sep in seps {
        names = names.into_iter().flat_map(|n| n.split(sep)).collect();
    }
    main(&credit) == main(&want) || names.iter().any(|n| n.trim() == want.trim())
}

/// „daft” to „Daft Punk”: część nazwy staje się najczęściej słuchanym wykonawcą, który ma słowo z takim początkiem.
fn whole_artist(typed: &str, known: &[String]) -> String {
    let want = fold(typed.trim());
    if want.is_empty() || known.iter().any(|a| by_artist(a, typed)) {
        return typed.into();
    }
    let starts = |a: &&String| {
        let a = fold(a);
        a.starts_with(&want) || a.contains(&format!(" {want}"))
    };
    known.iter().find(starts).cloned().unwrap_or(typed.into())
}

/// Czyta bazę, więc poza wątkiem okna.
pub fn smart_artist(typed: &str) -> String {
    let sql =
        "SELECT artist FROM (SELECT artist FROM plays UNION ALL SELECT artist FROM lib_tracks)
               GROUP BY artist ORDER BY COUNT(*) DESC";
    let known = crate::db::with_read(|c| {
        let mut q = c.prepare(sql)?;
        let rows = q.query_map([], |r| r.get(0))?;
        rows.collect::<rusqlite::Result<Vec<String>>>()
    });
    whole_artist(typed, &known.unwrap_or_default())
}

/// Fraza na granicach słów: „live” nie trafia w „Alive”. Pisma bez spacji granic nie mają, więc wystarcza sam ciąg.
fn has_word(title: &str, want: &str) -> bool {
    let (title, want) = (fold(title), fold(want));
    let want = want.trim();
    let loose = want.chars().any(|c| c >= '\u{0e00}');
    title.match_indices(want).any(|(i, m)| {
        let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        loose || (edge(title[..i].chars().next_back()) && edge(title[i + m.len()..].chars().next()))
    })
}

/// Warunki, które baza rozstrzyga od razu.
fn matches(c: &Connection, rule: &Rule, t: &LibTrack) -> rusqlite::Result<bool> {
    let set = |v: &Option<String>| v.clone().filter(|v| !v.trim().is_empty());
    if set(&rule.artist).is_some_and(|a| !by_artist(&t.artist, &a))
        || set(&rule.word).is_some_and(|w| !has_word(&t.title, &w))
    {
        return Ok(false);
    }
    let artist = crate::db::artist_key(&t.artist);
    if rule.liked {
        let yes: bool = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM liked WHERE video_id=?1) OR EXISTS(SELECT 1 FROM ratings
               WHERE rating>0 AND (video_id=?1 OR (artist_key=?2 AND title=?3 COLLATE NOCASE)))",
            [&t.id, &artist, &t.title],
            |r| r.get(0),
        )?;
        if !yes {
            return Ok(false);
        }
    }
    if rule.no_skips {
        // pominięcie raz na jakiś czas nic nie znaczy; odpada utwór pomijany co najmniej co drugi raz
        let often: Option<bool> = c.query_row(
            "SELECT SUM(skipped<>0) * 2 >= COUNT(*) FROM plays WHERE artist_key=?1 AND title_key=?2",
            [&artist, &crate::db::title_key(&t.title)],
            |r| r.get(0),
        )?;
        return Ok(often != Some(true));
    }
    Ok(true)
}

/// Rok z tagów pliku na dysku, a bez niego z Deezera; Some(0) to rok sprawdzony i nieznany.
fn year_of(c: &Connection, t: &LibTrack, checked: Option<u32>) -> rusqlite::Result<Option<u32>> {
    let keys = [
        crate::db::artist_key(&t.artist),
        crate::db::title_key(&t.title),
    ];
    let own = c
        .query_row(
            "SELECT year FROM local_files WHERE artist_key=?1 AND title_key=?2 AND year>0 LIMIT 1",
            keys,
            |r| r.get(0),
        )
        .optional()?;
    Ok(own.or(checked))
}

/// None, gdy tempa, gatunku albo roku utworu jeszcze nikt nie sprawdził.
fn fits(c: &Connection, rule: &Rule, t: &LibTrack) -> rusqlite::Result<Option<bool>> {
    if !matches(c, rule, t)? {
        return Ok(Some(false));
    }
    if rule.bpm.is_none() && rule.genre.is_none() && rule.years.is_none() {
        return Ok(Some(true));
    }
    let f = crate::db::feel_get(c, &t.id)?;
    let year = match rule.years {
        Some((from, to)) => year_of(c, t, f.year)?.map(|y| (from.max(1)..=to).contains(&y)),
        None => Some(true),
    };
    let tempo = rule.bpm.map(|(from, to)| {
        f.analyzed
            .then(|| f.bpm.is_some_and(|b| b >= from && b < to))
    });
    let genre = rule
        .genre
        .as_ref()
        .map(|g| f.genre.map(|x| x.eq_ignore_ascii_case(g)));
    let known = [
        tempo.unwrap_or(Some(true)),
        genre.unwrap_or(Some(true)),
        year,
    ];
    if known.contains(&Some(false)) {
        return Ok(Some(false));
    }
    Ok((!known.contains(&None)).then_some(true))
}

fn heard(
    c: &Connection,
    rule: &Rule,
    since: i64,
    take: &mut dyn FnMut(LibTrack) -> rusqlite::Result<bool>,
) -> rusqlite::Result<()> {
    songs_of(c, &heard_sql(rule), &[&since], take)
}

fn heard_sql(rule: &Rule) -> String {
    match rule.pick {
        Pick::Forgotten => format!(
            "SELECT artist_key, title_key, SUM({SECS}) secs, SUM(skipped=0) n, MAX(at) last
             FROM plays GROUP BY artist_key, title_key HAVING last<?1 AND n>0 ORDER BY secs DESC, last DESC"
        ),
        _ => format!(
            "SELECT artist_key, title_key, SUM({SECS}) secs, COUNT(*) n, MAX(at) last
             FROM plays WHERE skipped=0 AND at>=?1 GROUP BY artist_key, title_key ORDER BY secs DESC, last DESC"
        ),
    }
}

/// Utwory z pogrupowanych odsłuchów: wykonawca, tytuł, sekundy, liczba i data ostatniego.
fn songs_of(
    c: &Connection,
    sql: &str,
    args: &[&dyn ToSql],
    take: &mut dyn FnMut(LibTrack) -> rusqlite::Result<bool>,
) -> rusqlite::Result<()> {
    // ten sam utwór bywa pod kilkoma id, a z importu nie ma żadnego: gra ostatnio słuchane wydanie
    let mut song = c.prepare(
        "SELECT p.video_id, p.title, p.artist, COALESCE(p.album, t.album), COALESCE(p.duration, t.duration),
                t.cover, COALESCE(t.added_at, 0)
         FROM plays p LEFT JOIN lib_tracks t ON t.video_id=p.video_id
         WHERE p.artist_key=?1 AND p.title_key=?2 AND p.video_id<>''
           AND NOT EXISTS (SELECT 1 FROM ratings r WHERE r.video_id=p.video_id AND r.rating<0)
         ORDER BY p.at DESC LIMIT 1",
    )?;
    let mut groups = c.prepare(sql)?;
    let mut rows = groups.query(args)?;
    while let Some(g) = rows.next()? {
        let (artist, title): (String, String) = (g.get(0)?, g.get(1)?);
        let (plays, last) = (g.get(3)?, g.get(4)?);
        let found = song
            .query_row([artist, title], |r| {
                Ok(LibTrack {
                    plays,
                    last_played: last,
                    ..LibTrack::head(r)?
                })
            })
            .optional()?;
        if let Some(t) = found {
            if !take(t)? {
                break;
            }
        }
    }
    Ok(())
}

fn added(
    c: &Connection,
    since: i64,
    take: &mut dyn FnMut(LibTrack) -> rusqlite::Result<bool>,
) -> rusqlite::Result<()> {
    let mut q = c.prepare(
        "SELECT x.*, (SELECT COUNT(*) FROM plays p WHERE p.video_id=x.video_id AND p.skipped=0),
                (SELECT MAX(at) FROM plays p WHERE p.video_id=x.video_id)
         FROM (
           SELECT video_id, title, artist, album, duration, cover, added_at FROM lib_tracks
           UNION ALL
           SELECT r.video_id, r.title,
                  COALESCE(r.artist, (SELECT p.artist FROM plays p WHERE p.artist_key=r.artist_key LIMIT 1), r.artist_key),
                  NULL, NULL, NULL, r.at
           FROM ratings r WHERE r.rating>0 AND r.title<>'' AND r.video_id NOT IN (SELECT video_id FROM lib_tracks)
         ) x
         WHERE x.added_at>=?1
           AND NOT EXISTS (SELECT 1 FROM ratings r WHERE r.video_id=x.video_id AND r.rating<0)
         ORDER BY x.added_at DESC",
    )?;
    let mut rows = q.query([since])?;
    while let Some(r) = rows.next()? {
        let t = LibTrack {
            plays: r.get(7)?,
            last_played: r.get(8)?,
            ..LibTrack::head(r)?
        };
        if !take(t)? {
            break;
        }
    }
    Ok(())
}

/// Utwory z reguły i te przed końcem listy, których tempa albo gatunku jeszcze nie znamy.
pub fn pick(
    c: &Connection,
    rule: &Rule,
    now: i64,
) -> rusqlite::Result<(Vec<LibTrack>, Vec<LibTrack>)> {
    let since = match rule.days {
        0 if rule.pick == Pick::Forgotten => now,
        0 => 0,
        d => now - i64::from(d) * DAY_MS,
    };
    let (mut rows, mut pending) = (Vec::new(), Vec::new());
    let mut take = |t: LibTrack| {
        match fits(c, rule, &t)? {
            Some(true) => rows.push(t),
            None if pending.len() < MAX_PENDING => pending.push(t),
            _ => {}
        }
        Ok(rows.len() < rule.limit as usize)
    };
    match rule.pick {
        Pick::Added => added(c, since, &mut take)?,
        _ => heard(c, rule, since, &mut take)?,
    }
    let mut tags = c.prepare("SELECT tag FROM lib_tags WHERE video_id=?1 ORDER BY tag")?;
    for t in &mut rows {
        t.tags = tags.query_map([&t.id], |r| r.get(0))?.flatten().collect();
    }
    Ok((rows, pending))
}

pub fn rule_of(c: &Connection, collection: i64) -> rusqlite::Result<Option<Rule>> {
    let json: Option<String> = c
        .query_row(
            "SELECT rule FROM lib_collections WHERE id=?1",
            params![collection],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    Ok(json.and_then(|j| serde_json::from_str(&j).ok()))
}

/// Utwory, którym trzeba sprawdzić tempo albo gatunek, żeby reguła mogła o nich zdecydować.
pub fn lib_smart_pending(id: i64) -> Result<Vec<LibTrack>, String> {
    crate::db::with_read(|c| {
        Ok(match rule_of(c, id)? {
            Some(rule) => pick(c, &rule, crate::db::now_ms())?.1,
            None => Vec::new(),
        })
    })
}

const MIX_SONGS: usize = 50;
// krótszy miks to kilka przypadkowych utworów, a nie lista do słuchania
const MIX_MIN: usize = 8;
// pory po 6 godzin od 5 rano: rano, popołudnie, wieczór i noc
const PART: &str = "(strftime('%H', at/1000, 'unixepoch', 'localtime') + 19) % 24 / 6";
const WEEKEND: &str = "strftime('%w', at/1000, 'unixepoch', 'localtime') IN ('0','6')";

/// Miksy z samej historii tego komputera, bez sieci.
#[derive(Serialize, Debug)]
pub struct OwnMixes {
    /// Pora dnia z `day`: 0 rano, 1 popołudnie, 2 wieczór, 3 noc.
    part: u8,
    day: Vec<LibTrack>,
    repeat: Vec<LibTrack>,
    forgotten: Vec<LibTrack>,
    year: Vec<LibTrack>,
}

fn mixes(c: &Connection, now: i64) -> rusqlite::Result<OwnMixes> {
    let mix = |sql: &str, args: &[&dyn ToSql]| {
        let mut rows = Vec::new();
        songs_of(c, sql, args, &mut |t| {
            rows.push(t);
            Ok(rows.len() < MIX_SONGS)
        })?;
        if rows.len() < MIX_MIN {
            rows.clear();
        }
        Ok::<_, rusqlite::Error>(rows)
    };
    let part = c.query_row(&format!("SELECT {PART} FROM (SELECT ?1 at)"), [now], |r| {
        r.get(0)
    })?;
    let span = |days: i64| now - days * DAY_MS;
    let group = format!(
        "SELECT artist_key, title_key, SUM({SECS}) secs, SUM(skipped=0) n, MAX(at) last FROM plays"
    );
    Ok(OwnMixes {
        part,
        // weekend i dni robocze brzmią inaczej, więc odsłuch z takiego samego dnia liczy się podwójnie
        day: mix(
            &format!(
                "{group} WHERE skipped=0 AND at>=?1 AND {PART}=?2 GROUP BY artist_key, title_key
                 ORDER BY SUM(1 + ({WEEKEND} = (SELECT {WEEKEND} FROM (SELECT ?3 at)))) DESC, secs DESC"
            ),
            &[&span(90), &part, &now],
        )?,
        repeat: mix(
            &format!(
                "{group} WHERE skipped=0 AND at>=?1 GROUP BY artist_key, title_key
                 HAVING n>1 ORDER BY n DESC, secs DESC"
            ),
            &[&span(30)],
        )?,
        forgotten: mix(
            &format!(
                "{group} GROUP BY artist_key, title_key
                 HAVING last<?1 AND n>2 ORDER BY n DESC, secs DESC"
            ),
            &[&span(90)],
        )?,
        year: mix(
            &format!(
                "{group} WHERE skipped=0 AND at BETWEEN ?1 AND ?2 GROUP BY artist_key, title_key
                 ORDER BY n DESC, secs DESC"
            ),
            &[&span(380), &span(350)],
        )?,
    })
}

pub fn own_mixes() -> Result<OwnMixes, String> {
    crate::db::with_read(|c| mixes(c, crate::db::now_ms()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 400 * DAY_MS;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        crate::library::migrate(&c);
        crate::local_files::migrate(&c);
        c
    }

    fn play(c: &Connection, id: &str, song: &str, days_ago: i64, listened: f64, skipped: bool) {
        c.execute(
            "INSERT INTO plays(video_id,title,artist,duration,listened,at,skipped,artist_key,title_key)
             VALUES(?1,?2,'Band',200,?3,?4,?5,'band',?6)",
            params![id, song, listened, NOW - days_ago * DAY_MS, skipped, song.to_lowercase()],
        )
        .unwrap();
    }

    fn rule(pick: Pick, days: u32) -> Rule {
        Rule {
            pick,
            days,
            bpm: None,
            genre: None,
            limit: 50,
            artist: None,
            years: None,
            word: None,
            liked: false,
            no_skips: false,
        }
    }

    fn ids(c: &Connection, r: &Rule) -> (Vec<String>, Vec<String>) {
        let (a, b) = pick(c, r, NOW).unwrap();
        let ids = |v: Vec<LibTrack>| v.into_iter().map(|t| t.id).collect();
        (ids(a), ids(b))
    }

    #[test]
    fn most_played_counts_time_and_joins_releases() {
        let c = db();
        play(&c, "short", "Short", 1, 30.0, false);
        play(&c, "short", "Short", 2, 30.0, false);
        play(&c, "long", "Long", 3, 190.0, false);
        play(&c, "old", "Old", 90, 999.0, false);
        // import z Last.fm bez id i czasu słuchania: liczy się długość, a gra ostatnie znane wydanie
        play(&c, "", "Short", 4, 0.0, false);
        play(&c, "", "Nowhere", 4, 0.0, false);
        play(&c, "skip", "Skip", 1, 900.0, true);
        assert_eq!(ids(&c, &rule(Pick::Most, 30)).0, ["short", "long"]);
        assert_eq!(ids(&c, &rule(Pick::Most, 0)).0, ["old", "short", "long"]);
        c.execute(
            "INSERT INTO ratings(video_id,rating,at) VALUES('long',-1,0)",
            [],
        )
        .unwrap();
        let one = Rule {
            limit: 1,
            ..rule(Pick::Most, 30)
        };
        assert_eq!(ids(&c, &rule(Pick::Most, 30)).0, ["short"]);
        assert_eq!(ids(&c, &one).0, ["short"]);
    }

    #[test]
    fn forgotten_means_not_even_skipped_lately() {
        let c = db();
        play(&c, "a", "A", 200, 100.0, false);
        play(&c, "b", "B", 200, 300.0, false);
        play(&c, "b", "B", 5, 2.0, true);
        play(&c, "c", "C", 100, 300.0, false);
        assert_eq!(ids(&c, &rule(Pick::Forgotten, 90)).0, ["c", "a"]);
        assert_eq!(ids(&c, &rule(Pick::Forgotten, 180)).0, ["a"]);
    }

    #[test]
    fn added_takes_the_library_and_liked_songs() {
        let c = db();
        let day = |d: i64| NOW - d * DAY_MS;
        c.execute_batch(&format!(
            "INSERT INTO lib_tracks(video_id,title,artist,added_at,artist_key) VALUES
               ('lib','L','Band',{},'band'),('both','B','Band',{},'band'),('old','O','Band',{},'band');
             INSERT INTO ratings(video_id,rating,title,artist_key,artist,at) VALUES
               ('liked',1,'K','the band','The Band',{}),('both',1,'B','band','Band',{}),('no',-1,'N','band','Band',{});
             INSERT INTO lib_tags VALUES('lib','gym');",
            day(3), day(2), day(50), day(1), day(1), day(1)
        ))
        .unwrap();
        let (rows, _) = pick(&c, &rule(Pick::Added, 30), NOW).unwrap();
        let got: Vec<_> = rows
            .iter()
            .map(|t| (t.id.as_str(), t.artist.as_str()))
            .collect();
        assert_eq!(
            got,
            [("liked", "The Band"), ("both", "Band"), ("lib", "Band")]
        );
        assert_eq!(rows[2].tags, ["gym"]);
    }

    #[test]
    fn own_mixes_come_from_the_time_and_the_count_of_plays() {
        let c = db();
        let hour = |h: i64| h as f64 / 24.0;
        let at = |id: &str, days: f64| {
            c.execute(
                "INSERT INTO plays(video_id,title,artist,duration,listened,at,artist_key,title_key)
                 VALUES(?1,?1,'Band',200,100,?2,'band',?1)",
                params![id, NOW - (days * DAY_MS as f64) as i64],
            )
            .unwrap();
        };
        for i in 0..8 {
            // o tej samej godzinie co tydzień i 12 godzin wcześniej, czyli w innej porze dnia
            at(&format!("now{i}"), 7.0);
            at(&format!("other{i}"), 7.0 + hour(12));
            for d in [100.0, 101.0, 102.0] {
                at(&format!("gone{i}"), d);
            }
            at(&format!("then{i}"), 365.0);
        }
        at("now5", 14.0);
        let ids = |v: &[LibTrack]| v.iter().map(|t| t.id.clone()).collect::<Vec<_>>();
        let m = mixes(&c, NOW).unwrap();
        assert!(ids(&m.day).iter().all(|id| id.starts_with("now")));
        assert_eq!((m.day.len(), m.day[0].id.as_str()), (8, "now5"));
        assert!(
            m.repeat.is_empty(),
            "jeden utwór zagrany dwa razy to za mało"
        );
        assert!(ids(&m.forgotten).iter().all(|id| id.starts_with("gone")));
        assert!(ids(&m.year).iter().all(|id| id.starts_with("then")));
        assert_eq!((m.forgotten.len(), m.year.len()), (8, 8));
        for i in 0..8 {
            at(&format!("other{i}"), 1.0);
        }
        assert_eq!(mixes(&c, NOW).unwrap().repeat.len(), 9);
    }

    #[test]
    fn tempo_and_genre_wait_for_unknown_songs() {
        let c = db();
        for (i, id) in ["fast", "slow", "nopulse", "unknown", "rock"]
            .iter()
            .enumerate()
        {
            play(&c, id, id, 1, 500.0 - i as f64, false);
        }
        crate::db::feel_put_tempo(&c, "fast", Some(130.0), None).unwrap();
        crate::db::feel_put_tempo(&c, "slow", Some(80.0), None).unwrap();
        crate::db::feel_put_tempo(&c, "nopulse", None, None).unwrap();
        crate::db::feel_put_tempo(&c, "rock", Some(149.9), None).unwrap();
        crate::db::feel_put_genre(&c, "rock", "Rock", 1991).unwrap();
        let tempo = Rule {
            bpm: Some((120.0, 150.0)),
            ..rule(Pick::Most, 0)
        };
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(ids(&c, &tempo), (s(&["fast", "rock"]), s(&["unknown"])));
        let both = Rule {
            genre: Some("rock".into()),
            ..tempo
        };
        assert_eq!(ids(&c, &both), (s(&["rock"]), s(&["fast", "unknown"])));
    }

    #[test]
    fn the_rule_survives_the_json_from_the_window() {
        let json = r#"{"pick":"forgotten","days":90,"bpm":[120,150],"genre":null,"limit":25}"#;
        let r: Rule = serde_json::from_str(json).unwrap();
        assert_eq!((r.pick, r.bpm), (Pick::Forgotten, Some((120.0, 150.0))));
        // lista zapisana przed nowymi regułami
        assert_eq!(
            (r.artist, r.years, r.word, r.liked, r.no_skips),
            (None, None, None, false, false)
        );
        let json = r#"{"pick":"most","days":0,"bpm":null,"genre":null,"limit":25,"years":[1990,1999],"noSkips":true}"#;
        let r: Rule = serde_json::from_str(json).unwrap();
        assert_eq!((r.years, r.no_skips), (Some((1990, 1999)), true));
    }

    #[test]
    fn a_part_of_a_name_becomes_the_artist_heard_most() {
        let known = ["Daft Punk", "Queen", "Queen Latifah", "The Weeknd"].map(String::from);
        let whole = |typed: &str| whole_artist(typed, &known);
        assert_eq!(
            (whole("daft"), whole("weeknd")),
            ("Daft Punk".into(), "The Weeknd".into())
        );
        assert_eq!(
            (whole("Queen"), whole("punk")),
            ("Queen".into(), "Daft Punk".into())
        );
        assert_eq!((whole("aft"), whole(" ")), ("aft".into(), " ".into()));
    }

    #[test]
    fn names_and_words_match_whole() {
        assert!(
            by_artist("Air", "air")
                && by_artist("Moby feat. Air", "AIR")
                && by_artist("Beyoncé & Jay-Z", "beyonce")
        );
        assert!(by_artist("Tyler, The Creator", "Tyler, The Creator"));
        assert!(!by_artist("Queen Latifah", "Queen") && !by_artist("Fairground", "Air"));
        assert!(
            has_word("Song (Live)", "live")
                && has_word("Żółć w tytule", "zolc w")
                && has_word("夜に駆ける", "夜")
        );
        assert!(!has_word("Alive", "live"));
    }

    #[test]
    fn liked_skipped_and_year_narrow_the_list() {
        let c = db();
        for (id, listened) in [("a", 400.0), ("b", 300.0), ("d", 200.0)] {
            play(&c, id, id, 1, listened, false);
        }
        play(&c, "a", "a", 2, 3.0, true);
        play(&c, "b", "b", 2, 100.0, false);
        play(&c, "b", "b", 3, 3.0, true);
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let all = rule(Pick::Most, 0);
        assert_eq!(
            ids(
                &c,
                &Rule {
                    no_skips: true,
                    ..all.clone()
                }
            )
            .0,
            ["b", "d"]
        );
        c.execute_batch(
            "INSERT INTO liked VALUES('a');
             INSERT INTO ratings(video_id,rating,title,artist_key,at) VALUES('other',1,'D','band',0);",
        )
        .unwrap();
        assert_eq!(
            ids(
                &c,
                &Rule {
                    liked: true,
                    ..all.clone()
                }
            )
            .0,
            ["a", "d"],
            "inne wydanie też jest polubione"
        );
        c.execute(
            "INSERT INTO local_files(path,artist,title,mtime,artist_key,title_key,year) VALUES('x','Band','a',0,'band','a',1994)",
            [],
        )
        .unwrap();
        crate::db::feel_put_genre(&c, "b", "", 0).unwrap();
        let years = Rule {
            years: Some((0, 1999)),
            ..all
        };
        assert_eq!(ids(&c, &years), (s(&["a"]), s(&["d"])));
    }
}
