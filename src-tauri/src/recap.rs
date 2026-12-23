use std::collections::{BTreeSet, HashMap};

use rusqlite::{params, Connection};
use serde::Serialize;

const TOP_ARTISTS: usize = 5;
const TOP_ALBUMS: usize = 5;
// okno pokazuje pięć, a pięćdziesiąt idzie do „zapisz jako playlistę”
const TOP_TRACKS: usize = 50;

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RecapArtist {
    // ostatni utwór wykonawcy: z niego okno zna jego stronę
    id: String,
    name: String,
    plays: u32,
    minutes: u32,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RecapTrack {
    id: String,
    title: String,
    artist: String,
    plays: u32,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RecapDay {
    date: String,
    minutes: u32,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Recap {
    plays: u32,
    minutes: u32,
    artists: u32,
    tracks: u32,
    new_artists: Option<u32>,
    top_artists: Vec<RecapArtist>,
    top_tracks: Vec<RecapTrack>,
    // tytuł to album, a id należy do ostatnio granego utworu z niego
    top_albums: Vec<RecapTrack>,
    hours: Vec<u32>,
    busiest_day: Option<RecapDay>,
    streak: u32,
}

struct Row {
    id: String,
    title: String,
    artist: String,
    title_key: String,
    artist_key: String,
    album: String,
    secs: f64,
    date: String,
    day: i64,
    hour: usize,
}

/// Odsłuchy, czas, pierwszy odsłuch, ostatni utwór i czy album ma coś poza piosenką o tej samej nazwie.
type Album<'a> = (u32, f64, usize, &'a Row, bool);

/// Najczęstsze pozycje; remis rozstrzyga czas słuchania, a potem pierwsze odtworzenie w okresie.
fn top<T>(mut v: Vec<(u32, f64, usize, T)>, n: usize) -> Vec<T> {
    v.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)).then(a.2.cmp(&b.2)));
    v.into_iter().take(n).map(|x| x.3).collect()
}

fn longest_run(days: &BTreeSet<i64>) -> u32 {
    let (mut best, mut run, mut prev) = (0u32, 0u32, None::<i64>);
    for &d in days {
        run = if prev == Some(d - 1) { run + 1 } else { 1 };
        best = best.max(run);
        prev = Some(d);
    }
    best
}

fn recap_in(c: &Connection, from: i64, to: i64) -> rusqlite::Result<Recap> {
    // import z Last.fm nie zna czasu słuchania, więc liczy się wtedy długość utworu
    let mut q = c.prepare(
        "SELECT video_id, title, artist, title_key, artist_key,
                CASE WHEN listened > 0 THEN listened ELSE COALESCE(duration, 0) END,
                date(at / 1000, 'unixepoch', 'localtime'),
                CAST(julianday(date(at / 1000, 'unixepoch', 'localtime')) AS INTEGER),
                CAST(strftime('%H', at / 1000, 'unixepoch', 'localtime') AS INTEGER),
                TRIM(COALESCE(album, ''))
         FROM plays WHERE skipped = 0 AND at >= ?1 AND at < ?2 ORDER BY at",
    )?;
    let rows: Vec<Row> = q
        .query_map(params![from, to], |r| {
            Ok(Row {
                id: r.get(0)?,
                title: r.get(1)?,
                // starsze wpisy mają w tym polu cały podpis z albumem
                artist: crate::scrobble_clean::credited_artist(&r.get::<_, String>(2)?).to_string(),
                title_key: r.get(3)?,
                artist_key: r.get(4)?,
                secs: r.get::<_, f64>(5)?.max(0.0),
                date: r.get(6)?,
                day: r.get(7)?,
                hour: r.get::<_, i64>(8)?.clamp(0, 23) as usize,
                album: r.get(9)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;

    let mut out = Recap {
        hours: vec![0; 24],
        ..Recap::default()
    };
    let mut hour_secs = [0f64; 24];
    let mut artists: HashMap<&str, (u32, f64, usize, &str, &str)> = HashMap::new();
    let mut albums: HashMap<(&str, String), Album> = HashMap::new();
    let mut tracks: HashMap<(&str, &str), (u32, f64, usize, &Row)> = HashMap::new();
    let mut days: HashMap<&str, f64> = HashMap::new();
    let mut day_set = BTreeSet::new();
    let mut total = 0f64;
    for (i, r) in rows.iter().enumerate() {
        total += r.secs;
        hour_secs[r.hour] += r.secs;
        *days.entry(&r.date).or_default() += r.secs;
        day_set.insert(r.day);
        let a = artists
            .entry(&r.artist_key)
            .or_insert((0, 0.0, i, &r.artist, ""));
        a.0 += 1;
        a.1 += r.secs;
        a.3 = &r.artist;
        // import z Last.fm nie zna id
        if !r.id.is_empty() {
            a.4 = &r.id;
        }
        if !r.album.is_empty() && !r.id.is_empty() {
            let key = crate::db::title_key(&r.album);
            // singiel nazywa się jak swój jedyny utwór i jest już na liście utworów
            let other = key != r.title_key;
            let b = albums
                .entry((&r.artist_key, r.album.to_lowercase()))
                .or_insert((0, 0.0, i, r, false));
            b.0 += 1;
            b.1 += r.secs;
            b.3 = r;
            b.4 |= other;
        }
        let t = tracks
            .entry((&r.artist_key, &r.title_key))
            .or_insert((0, 0.0, i, r));
        t.0 += 1;
        t.1 += r.secs;
        t.3 = r;
    }
    out.plays = rows.len() as u32;
    out.minutes = (total / 60.0).round() as u32;
    out.artists = artists.len() as u32;
    out.tracks = tracks.len() as u32;
    out.hours = hour_secs
        .iter()
        .map(|s| (s / 60.0).round() as u32)
        .collect();
    out.streak = longest_run(&day_set);
    out.busiest_day = days
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(a.0)))
        .map(|(date, s)| RecapDay {
            date: date.into(),
            minutes: (s / 60.0).round() as u32,
        });
    out.top_artists = top(
        artists
            .into_values()
            .map(|(n, s, i, name, id)| {
                (
                    n,
                    s,
                    i,
                    RecapArtist {
                        id: id.into(),
                        name: name.into(),
                        plays: n,
                        minutes: (s / 60.0).round() as u32,
                    },
                )
            })
            .collect(),
        TOP_ARTISTS,
    );
    out.top_tracks = top(
        tracks
            .into_values()
            .map(|(n, s, i, r)| {
                (
                    n,
                    s,
                    i,
                    RecapTrack {
                        id: r.id.clone(),
                        title: r.title.clone(),
                        artist: r.artist.clone(),
                        plays: n,
                    },
                )
            })
            .collect(),
        TOP_TRACKS,
    );
    out.top_albums = top(
        albums
            .into_values()
            .filter(|a| a.4)
            .map(|(n, s, i, r, _)| {
                (
                    n,
                    s,
                    i,
                    RecapTrack {
                        id: r.id.clone(),
                        title: r.album.clone(),
                        artist: r.artist.clone(),
                        plays: n,
                    },
                )
            })
            .collect(),
        TOP_ALBUMS,
    );
    // „cały czas” nie ma czego porównać, więc nowych wykonawców liczymy tylko w okresie z początkiem
    if from > 0 {
        out.new_artists = Some(c.query_row(
            "SELECT COUNT(*) FROM (SELECT MIN(at) AS first FROM plays WHERE skipped = 0 GROUP BY artist_key)
             WHERE first >= ?1 AND first < ?2",
            params![from, to],
            |r| r.get(0),
        )?);
    }
    Ok(out)
}

/// Podsumowanie słuchania w okresie [from, to) w milisekundach; granice liczy okno w czasie lokalnym.
pub fn listening_recap(from: i64, to: i64) -> Result<Recap, String> {
    if to <= from {
        return Err("empty range".into());
    }
    crate::db::with_read(|c| recap_in(c, from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400_000;
    // południe UTC wypada tego samego dnia w każdej strefie od -11 do +11 h
    const NOON: i64 = 1_767_268_800_000;

    fn add(
        c: &Connection,
        id: &str,
        title: &str,
        artist: &str,
        at: i64,
        listened: f64,
        skipped: bool,
    ) {
        c.execute(
            "INSERT INTO plays(video_id,title,artist,listened,at,skipped,artist_key,title_key) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![id, title, artist, listened, at, skipped, crate::db::artist_key(artist), crate::db::title_key(title)],
        )
        .unwrap();
    }

    #[test]
    fn recap_counts_minutes_tops_streaks_and_new_artists() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        add(
            &c,
            "old00000000",
            "Old",
            "Veteran",
            NOON - 40 * DAY,
            200.0,
            false,
        );
        for d in 0..3 {
            add(
                &c,
                "aaaaaaaaaaa",
                "Hit",
                if d == 2 { "Band • Hits" } else { "Band" },
                NOON + d * DAY,
                180.0,
                false,
            );
        }
        add(
            &c,
            "bbbbbbbbbbb",
            "Other",
            "band",
            NOON + 2 * DAY + 1000,
            120.0,
            false,
        );
        add(
            &c,
            "ccccccccccc",
            "Skip me",
            "Nobody",
            NOON + 2 * DAY,
            5.0,
            true,
        );
        add(
            &c,
            "ddddddddddd",
            "Again",
            "Veteran",
            NOON + 5 * DAY,
            60.0,
            false,
        );

        let r = recap_in(&c, NOON - DAY, NOON + 10 * DAY).unwrap();
        assert_eq!((r.plays, r.artists, r.tracks), (5, 2, 3));
        assert_eq!(r.minutes, 12);
        assert_eq!(r.hours.iter().sum::<u32>(), 12);
        assert_eq!(r.streak, 3);
        assert_eq!(r.new_artists, Some(1));
        assert_eq!(r.top_artists[0].name, "band");
        assert_eq!((r.top_artists[0].plays, r.top_artists[0].minutes), (4, 11));
        assert_eq!(r.top_tracks[0].title, "Hit");
        assert_eq!(r.top_tracks[0].plays, 3);
        assert_eq!(r.busiest_day.as_ref().unwrap().minutes, 5);

        let all = recap_in(&c, 0, NOON + 10 * DAY).unwrap();
        assert_eq!((all.plays, all.new_artists), (6, None));
        let empty = recap_in(&c, NOON + 20 * DAY, NOON + 30 * DAY).unwrap();
        assert_eq!(
            (empty.plays, empty.streak, empty.top_artists.len()),
            (0, 0, 0)
        );
        assert!(empty.busiest_day.is_none());
    }

    #[test]
    fn recap_keeps_fifty_tracks_for_the_playlist_and_five_artists() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        for i in 0..60i64 {
            let id = format!("{i:011}");
            add(
                &c,
                &id,
                &format!("T{i}"),
                &format!("A{i}"),
                NOON + i * 1000,
                60.0,
                false,
            );
        }
        let r = recap_in(&c, NOON - DAY, NOON + DAY).unwrap();
        assert_eq!((r.top_tracks.len(), r.top_artists.len()), (50, 5));
    }

    #[test]
    fn top_albums_skip_singles_and_know_a_track() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        for (n, (id, title, album)) in [
            ("aaaaaaaaaaa", "One", "Record"),
            ("bbbbbbbbbbb", "Record", "record"),
            ("ccccccccccc", "Single", "Single"),
            ("ccccccccccc", "Single", "Single"),
            ("ddddddddddd", "Loose", ""),
        ]
        .into_iter()
        .enumerate()
        {
            add(&c, id, title, "Band", NOON + n as i64, 60.0, false);
            c.execute(
                "UPDATE plays SET album=?1 WHERE at=?2",
                params![album, NOON + n as i64],
            )
            .unwrap();
        }
        let r = recap_in(&c, 0, NOON + DAY).unwrap();
        assert_eq!(r.top_albums.len(), 1);
        assert_eq!(
            (r.top_albums[0].title.as_str(), r.top_albums[0].plays),
            ("record", 2)
        );
        assert_eq!(r.top_albums[0].id, "bbbbbbbbbbb");
        assert_eq!(r.top_artists[0].id, "ddddddddddd");
    }
}
