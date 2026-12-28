use std::collections::HashMap;

use rusqlite::Connection;

use crate::db::{with_read, Recent};
use crate::lyrics::matching::normalize;

const MOST: usize = 3;

type Pair = (char, char);

fn pairs(word: &str, out: &mut Vec<Pair>) {
    out.clear();
    let mut last = ' ';
    for c in word.chars().chain([' ']) {
        out.push((last, c));
        last = c;
    }
}

fn alike(x: &[Pair], y: &mut Vec<Pair>) -> f64 {
    let total = x.len() + y.len();
    let mut hit = 0;
    for p in x {
        if let Some(i) = y.iter().position(|q| q == p) {
            y.swap_remove(i);
            hit += 1;
        }
    }
    2.0 * f64::from(hit) / total as f64
}

/// Każde słowo musi do czegoś pasować: całe, początkiem albo z literówką; wynik 0–1.
/// `buf`: jedna pamięć na całe szukanie, bo wierszy bywa kilkadziesiąt tysięcy.
fn fit(asked: &[(&str, Vec<Pair>)], text: &str, buf: &mut Vec<Pair>) -> Option<f64> {
    let mut sum = 0.0;
    for (a, x) in asked {
        let mut score = |w: &str| match () {
            () if w == *a => 1.0,
            () if w.starts_with(a) => 0.9,
            // krótkie słowa różnią się jedną literą od zbyt wielu innych; par jest o jedną więcej niż liter
            () if x.len() > 4 && w.len() > 3 => {
                pairs(w, buf);
                // literówka rzadko trafia w pierwszą literę, a „hinkik” i „pink” mają połowę wspólnych par
                let least = if x[0] == buf[0] { 0.5 } else { 0.6 };
                let close = if buf.len() > 4 { alike(x, buf) } else { 0.0 };
                Some(close).filter(|s| *s >= least).unwrap_or(0.0) * 0.8
            }
            () => 0.0,
        };
        let best = text.split(' ').map(&mut score).fold(0.0, f64::max);
        if best == 0.0 {
            return None;
        }
        sum += best;
    }
    Some(sum / asked.len() as f64)
}

fn find(c: &Connection, query: &str) -> rusqlite::Result<Vec<Recent>> {
    let asked = normalize(query);
    if asked.chars().count() < 2 {
        return Ok(Vec::new());
    }
    let mut buf = Vec::new();
    let asked: Vec<(&str, Vec<Pair>)> = asked
        .split(' ')
        .map(|a| {
            pairs(a, &mut buf);
            (a, buf.clone())
        })
        .collect();
    // przez indeks każde odtworzenie to osobny skok po pliku, a kolejność grup i tak jest ta sama
    let mut st = c.prepare_cached(
        "SELECT video_id, title, artist, album, COUNT(*) FROM plays NOT INDEXED
           WHERE video_id<>'' AND skipped=0 GROUP BY video_id
         UNION ALL SELECT video_id, title, artist, album, 2 FROM lib_tracks
         UNION ALL SELECT video_id, title, COALESCE(artist, artist_key), NULL, 4 FROM ratings
           WHERE rating>0 AND title<>''
         UNION ALL SELECT path, title, artist, album, NULL FROM local_files",
    )?;
    let rows = st.query_map([], |r| {
        let weight: Option<i64> = r.get(4)?;
        let id: String = r.get(0)?;
        let song = Recent {
            id: if weight.is_none() {
                crate::local_files::local_id(&id)
            } else {
                id
            },
            r#type: "track",
            title: r.get(1)?,
            artist: r.get(2)?,
            album: r.get(3)?,
            cover: "",
            heard_at: None,
        };
        Ok((song, weight.unwrap_or(2)))
    })?;
    // ten sam utwór ma zwykle kilka id: teledysk, album i wersję z listy
    let mut best: HashMap<String, (f64, i64, Recent)> = HashMap::new();
    for (song, weight) in rows.flatten() {
        let name = normalize(&format!("{} {}", song.title, song.artist));
        let Some(score) = fit(&asked, &name, &mut buf) else {
            continue;
        };
        let entry = best.entry(name).or_insert_with(|| (score, 0, song));
        entry.1 += weight;
    }
    let mut found: Vec<_> = best
        .into_values()
        .map(|(score, weight, song)| (score * (1.0 + (weight as f64).ln_1p() / 10.0), song))
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
    Ok(found.into_iter().take(MOST).map(|f| f.1).collect())
}

/// Utwory z historii, biblioteki i polubionych pasujące do wpisywanego tekstu, najczęściej słuchane najpierw.
pub fn db_known(query: String) -> Result<Vec<Recent>, String> {
    with_read(|c| find(c, &query))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        crate::library::migrate(&c);
        crate::local_files::migrate(&c);
        let play = |id: &str, title: &str, artist: &str, times: i64| {
            for at in 0..times {
                c.execute(
                    "INSERT INTO plays(video_id, title, artist, at, artist_key, title_key) VALUES(?1, ?2, ?3, ?4, '', '')",
                    rusqlite::params![id, title, artist, at],
                )
                .unwrap();
            }
        };
        play("a", "Żółte Światła", "Łąka Band", 1);
        play("b", "Midnight Road", "The Harbor", 2);
        play("c", "Midnight Rain", "Paper Lanterns", 40);
        play("d", "Midnight Rain (Official Video)", "Paper Lanterns", 3);
        c.execute(
            "INSERT INTO ratings(video_id, rating, title, artist, at) VALUES('e', 1, 'Copper Sky', 'Nora Vale', 0),
             ('f', -1, 'Copper Moon', 'Nora Vale', 0)",
            [],
        )
        .unwrap();
        c
    }

    fn ids(q: &str) -> Vec<String> {
        let found = find(&db(), q).unwrap();
        found.into_iter().map(|t| t.id).collect()
    }

    #[test]
    fn the_song_heard_most_comes_first_and_once() {
        assert_eq!(ids("midn"), ["c", "b"]);
        assert_eq!(ids("midnight road"), ["b"]);
    }

    #[test]
    fn typos_missing_accents_and_any_order_still_match() {
        assert_eq!(ids("zolte swiatla"), ["a"]);
        assert_eq!(ids("laka zolte"), ["a"]);
        assert_eq!(ids("harber midnigt road"), ["b"]);
        assert_eq!(ids("nidnight road"), ["b"]);
    }

    #[test]
    fn plain_titles_are_cleaned_the_same_as_the_rest() {
        for s in ["Don't  Stop, Me-Now! ", "R.E.M.", "", "?!", "1999 - 24/7 ]"] {
            // nawias wyłącza skrót dla zwykłych tytułów, a sam i tak wypada
            assert_eq!(normalize(s), normalize(&format!("{s}(x)")), "{s}");
        }
    }

    #[test]
    fn liked_songs_count_and_disliked_ones_do_not() {
        assert_eq!(ids("copper"), ["e"]);
    }

    #[test]
    fn a_word_that_fits_nothing_rules_the_song_out() {
        assert!(ids("midnight zeppelin").is_empty());
        assert!(ids("m").is_empty());
        let mut x = Vec::new();
        pairs("hinkik", &mut x);
        assert!(fit(&[("hinkik", x)], "pink floyd", &mut Vec::new()).is_none());
        assert!(ids("?!").is_empty());
    }
}
