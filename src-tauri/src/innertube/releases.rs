//! Premiery obserwowanych wykonawców: ich strony co pół dnia, data z samego utworu i powiadomienie w dniu wydania.
use std::collections::HashMap;
use std::future::Future;

use rusqlite::params;
use tauri::AppHandle;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use super::parse::{release_shelves, tracks_out, ReleaseRow};
use super::*;

const DAY: i64 = 86_400;
/// Tyle wstecz sięga strona nowości.
const WINDOW: i64 = 60 * DAY;
const RECHECK: i64 = 12 * 3600;
/// Po dłuższej przerwie w działaniu Zenitha premiera sprzed tygodni nie jest już wiadomością.
const TELL: i64 = 3 * DAY;

const FIRST_LOOK: Duration = Duration::from_secs(90);
const NEXT_LOOK: Duration = Duration::from_secs(30 * 60);

// cała strona wykonawcy to 37 KB, a po przycięciu 7
const ARTIST_FIELDS: &str = "contents.singleColumnBrowseResultsRenderer.tabs.tabRenderer.content.\
sectionListRenderer.contents.musicCarouselShelfRenderer.contents.musicTwoRowItemRenderer(title.runs.text,\
subtitle.runs.text,subtitleBadges.musicInlineBadgeRenderer.icon,thumbnailRenderer,navigationEndpoint.browseEndpoint)";
const ALBUM_FIELDS: &str =
    "contents.twoColumnBrowseResultsRenderer.secondaryContents.sectionListRenderer.contents.\
musicShelfRenderer.contents.musicResponsiveListItemRenderer(playlistItemData.videoId,musicItemRendererDisplayPolicy)";
const DATE_FIELDS: &str = "microformat.microformatDataRenderer.publishDate";

#[derive(Deserialize, Clone)]
pub struct Followed {
    id: String,
    name: String,
}

/// Teksty powiadomienia; w zasobniku okna z tłumaczeniami może nie być.
#[derive(Deserialize, Clone)]
pub struct Words {
    one: String,
    many: String,
}

#[derive(Clone)]
struct Watch {
    lang: String,
    words: Words,
    artists: Vec<Followed>,
}

static WATCH: Mutex<Option<Watch>> = Mutex::new(None);
static CHECKING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn watch() -> Option<Watch> {
    WATCH.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

fn now() -> i64 {
    crate::now_secs() as i64
}

fn follow(c: &rusqlite::Connection, artists: &[Followed]) -> rusqlite::Result<()> {
    let tx = c.unchecked_transaction()?;
    let ids = serde_json::to_string(&artists.iter().map(|a| &a.id).collect::<Vec<_>>())
        .unwrap_or_default();
    for table in ["releases", "followed"] {
        tx.execute(
            &format!(
                "DELETE FROM {table} WHERE artist_id NOT IN (SELECT value FROM json_each(?1))"
            ),
            [&ids],
        )?;
    }
    tx.execute(
        "INSERT OR IGNORE INTO followed(artist_id) SELECT value FROM json_each(?1)",
        [&ids],
    )?;
    tx.commit()
}

/// Wykonawcy, których strony pilnujemy; kto z listy zniknął, zabiera ze sobą swoje premiery.
#[tauri::command(async)]
pub fn releases_follow(
    webview: Webview,
    artists: Vec<Followed>,
    lang: String,
    words: Words,
) -> Result<(), String> {
    crate::auth_store::main_window_only(&webview)?;
    let artists: Vec<Followed> = artists
        .into_iter()
        .filter(|a| a.id.starts_with("UC"))
        .collect();
    crate::db::with(|c| follow(c, &artists))?;
    *WATCH.lock().unwrap_or_else(|p| p.into_inner()) = Some(Watch {
        lang,
        words,
        artists,
    });
    Ok(())
}

fn list(c: &rusqlite::Connection, since: i64, untold: bool) -> rusqlite::Result<Vec<Value>> {
    let mut q = c.prepare_cached(
        "SELECT track, kind, released FROM releases
         WHERE released >= ?1 AND (?2 = 0 OR told = 0) ORDER BY released DESC, rowid",
    )?;
    let rows = q.query_map(params![since, untold], |r| {
        let mut track: Value = serde_json::from_str(&r.get::<_, String>(0)?).unwrap_or_default();
        track["kind"] = json!(r.get::<_, String>(1)?);
        track["released"] = json!(r.get::<_, i64>(2)? * 1000);
        Ok(track)
    })?;
    rows.collect()
}

fn all_told(c: &rusqlite::Connection) -> rusqlite::Result<usize> {
    c.execute("UPDATE releases SET told = 1 WHERE told = 0", [])
}

/// Zapisane premiery od najnowszych; pokazane w oknie nie wracają już w powiadomieniu.
#[tauri::command(async)]
pub fn releases_list() -> Result<Vec<Value>, String> {
    crate::db::with(|c| {
        let rows = list(c, now() - WINDOW, false)?;
        all_told(c)?;
        Ok(rows)
    })
}

/// Sprawdza wykonawców, których pora minęła.
#[tauri::command]
pub async fn releases_check(app: AppHandle) -> Result<(), String> {
    check(&app).await
}

pub(super) async fn masked(
    ctx: &Ctx,
    action: &str,
    fields: Value,
    mask: &str,
) -> Result<Value, String> {
    let reply = post_masked(ctx, action, &request(ctx, fields), 14, Some(mask)).await?;
    if !reply.ok() {
        return Err(format!("{action} HTTP {}", reply.status));
    }
    parse_json(&reply)
}

async fn published(ctx: &Ctx, video: &str) -> Result<i64, String> {
    let data = masked(ctx, "player", json!({ "videoId": video }), DATE_FIELDS).await?;
    Ok(
        data["microformat"]["microformatDataRenderer"]["publishDate"]
            .as_str()
            .and_then(|d| OffsetDateTime::parse(d, &Rfc3339).ok())
            .map_or(0, OffsetDateTime::unix_timestamp),
    )
}

/// None, gdy płyta dopiero wyjdzie: YouTube pokazuje ją wcześniej z paroma singlami i wyszarzoną resztą.
async fn released(ctx: &Ctx, id: String) -> Result<Option<i64>, String> {
    let data = masked(ctx, "browse", json!({ "browseId": id }), ALBUM_FIELDS).await?;
    let (out, all) = tracks_out(&data);
    let (Some(first), Some(last)) = (out.first(), out.last()) else {
        return Ok(None);
    };
    if out.len() * 2 < all {
        return Ok(None);
    }
    // rozszerzone wydanie zaczyna się starymi nagraniami, a nowe ma na końcu
    let mut at = published(ctx, first).await?;
    if last != first {
        at = at.max(published(ctx, last).await?);
    }
    Ok(Some(at))
}

/// Nowe pozycje z półek ułożonych od najnowszych; o datę pyta tylko tyle razy, ile musi.
async fn fresh<F, Fut>(
    shelves: Vec<Vec<ReleaseRow>>,
    known: &HashMap<String, i64>,
    seen_before: bool,
    now: i64,
    date: F,
) -> Result<Vec<(ReleaseRow, i64)>, String>
where
    F: Fn(String) -> Fut,
    Fut: Future<Output = Result<Option<i64>, String>>,
{
    let since = now - WINDOW;
    let year = OffsetDateTime::from_unix_timestamp(since).map_or(0, |d| d.year());
    let mut found = Vec::new();
    for shelf in shelves {
        let mut above_known = seen_before;
        for row in shelf {
            if row.year < year {
                break;
            }
            let at = match known.get(&row.track.id) {
                Some(&at) => {
                    above_known = false;
                    at
                }
                None => {
                    let Some(at) = date(row.track.id.clone()).await? else {
                        continue;
                    };
                    // singiel z wydanej wcześniej płyty ma jej datę, choć na półce pojawił się dopiero teraz
                    let at = if at < since && above_known { now } else { at };
                    found.push((row, at));
                    at
                }
            };
            if at < since {
                break;
            }
        }
    }
    Ok(found)
}

fn save(
    c: &rusqlite::Connection,
    artist: &Followed,
    found: &[(ReleaseRow, i64)],
    now: i64,
) -> rusqlite::Result<()> {
    let tx = c.unchecked_transaction()?;
    for (row, at) in found {
        let mut track = row.track.clone();
        track.artist = artist.name.clone();
        track.artist_id = Some(artist.id.clone());
        tx.execute(
            "INSERT OR IGNORE INTO releases(id, artist_id, track, kind, released) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                track.id,
                artist.id,
                serde_json::to_string(&track).unwrap_or_default(),
                row.kind,
                at
            ],
        )?;
    }
    tx.execute(
        "UPDATE followed SET checked = ?1 WHERE artist_id = ?2",
        params![now, artist.id],
    )?;
    tx.commit()
}

async fn look_at(ctx: &Ctx, artist: &Followed, checked: i64) -> Result<(), String> {
    let data = masked(
        ctx,
        "browse",
        json!({ "browseId": artist.id }),
        ARTIST_FIELDS,
    )
    .await?;
    let known = crate::db::with(|c| {
        let mut q = c.prepare_cached("SELECT id, released FROM releases")?;
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<rusqlite::Result<HashMap<String, i64>>>()
    })?;
    let now = now();
    let shelves = release_shelves(&data, &Labels::default());
    let found = fresh(shelves, &known, checked > 0, now, |id| released(ctx, id)).await?;
    crate::db::with(|c| save(c, artist, &found, now))
}

async fn check(app: &AppHandle) -> Result<(), String> {
    let _one = CHECKING.lock().await;
    let Some(w) = watch() else {
        return Ok(());
    };
    let checked: HashMap<String, i64> = crate::db::with(|c| {
        let mut q = c.prepare_cached("SELECT artist_id, checked FROM followed")?;
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect()
    })?;
    // jako gość: strona wykonawcy jest publiczna, a konto nie musi wiedzieć, że ktoś do niej zagląda
    let ctx = Ctx::with_cookie(app, &w.lang, String::new())?;
    let due: Vec<(Followed, i64)> = w
        .artists
        .into_iter()
        .filter_map(|a| {
            let at = *checked.get(&a.id)?;
            (now() - at >= RECHECK).then_some((a, at))
        })
        .collect();
    let ctx = &ctx;
    let mut looks = futures_util::stream::iter(due)
        .map(|(a, at)| async move { look_at(ctx, &a, at).await })
        .buffer_unordered(3);
    // pojedynczy wykonawca bez strony nie zatrzymuje reszty, ale odmowa YouTube albo brak sieci już tak
    let mut misses = 0;
    while let Some(r) = looks.next().await {
        match r {
            Ok(()) => {
                misses = 0;
                let _ = tauri::Emitter::emit_to(app, "main", "zenith-releases", ());
            }
            Err(e) => {
                misses += 1;
                if misses >= 3 {
                    return Err(e);
                }
            }
        }
    }
    Ok(())
}

/// Tytuł i treść powiadomienia: jedna premiera z nazwy, więcej w jednym powiadomieniu z wykonawcami.
fn message(list: &[Value], words: &Words) -> Option<(String, String)> {
    let text = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_string();
    match list {
        [] => None,
        [one] => Some((
            text(one, "title"),
            words
                .one
                .replace("{artist}", one["artist"].as_str().unwrap_or_default()),
        )),
        many => {
            let mut names: Vec<String> = Vec::new();
            for r in many {
                let name = text(r, "artist");
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            Some((
                words.many.replace("{n}", &many.len().to_string()),
                names.join(", "),
            ))
        }
    }
}

async fn tell(app: &AppHandle) -> Result<(), String> {
    let Some(w) = watch() else {
        return Ok(());
    };
    let mut new = crate::db::with(|c| {
        let rows = list(c, now() - TELL, true)?;
        all_told(c)?;
        Ok(rows)
    })?;
    if crate::prefs::plugin_on("hide-explicit") {
        new.retain(|r| r["explicit"] != true);
    }
    let Some((title, body)) = message(&new, &w.words) else {
        return Ok(());
    };
    let open = match new.as_slice() {
        [one] => one["id"].as_str().unwrap_or_default(),
        _ => "",
    };
    crate::notify::release(app, title, body, &new[0]["cover"], open.into()).await
}

/// Powiadomienia działają też z zasobnika, więc pilnuje ich Rust, a nie okno.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_LOOK).await;
        loop {
            if crate::prefs::value("zenith_release_notify").as_deref() == Some("1") {
                let done = match check(&app).await {
                    Ok(()) => tell(&app).await,
                    e => e,
                };
                if let Err(e) = done {
                    crate::diag::warn(format!("[zenith] release check failed: {e}"));
                }
            }
            tokio::time::sleep(NEXT_LOOK).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const NOW: i64 = 1_765_500_000; // 12 grudnia 2025

    fn row(id: &str, year: i32) -> ReleaseRow {
        ReleaseRow {
            track: Track {
                id: id.into(),
                title: id.into(),
                kind: "album",
                ..Default::default()
            },
            kind: "Single".into(),
            year,
        }
    }

    fn run(
        rows: Vec<ReleaseRow>,
        known: &[(&str, i64)],
        seen_before: bool,
        dates: &[(&str, Option<i64>)],
    ) -> (Vec<(String, i64)>, Vec<String>) {
        let known = known.iter().map(|(k, v)| (k.to_string(), *v)).collect();
        let asked = RefCell::new(Vec::new());
        let found = tauri::async_runtime::block_on(fresh(
            vec![rows],
            &known,
            seen_before,
            NOW,
            |id: String| {
                let at = dates
                    .iter()
                    .find(|(k, _)| *k == id)
                    .expect("not expected")
                    .1;
                asked.borrow_mut().push(id);
                std::future::ready(Ok(at))
            },
        ))
        .unwrap();
        let found = found.into_iter().map(|(r, at)| (r.track.id, at)).collect();
        (found, asked.into_inner())
    }

    #[test]
    fn the_first_look_asks_for_dates_only_until_an_older_release() {
        let (found, asked) = run(
            vec![
                row("a", 2025),
                row("b", 2025),
                row("c", 2025),
                row("d", 2024),
            ],
            &[],
            false,
            &[("a", Some(NOW - DAY)), ("b", Some(NOW - 90 * DAY))],
        );
        assert_eq!(asked, ["a", "b"]);
        assert_eq!(
            found,
            [("a".into(), NOW - DAY), ("b".into(), NOW - 90 * DAY)]
        );
    }

    #[test]
    fn a_release_above_the_known_ones_is_new_even_with_an_old_recording() {
        let known = [("b", NOW - 20 * DAY), ("c", NOW - 90 * DAY)];
        let rows = || vec![row("a", 2025), row("b", 2025), row("c", 2025)];
        let old = [("a", Some(NOW - 200 * DAY))];
        assert_eq!(run(rows(), &known, true, &old).0, [("a".to_string(), NOW)]);
        // przy pierwszym spojrzeniu nie wiadomo, kiedy doszła, więc liczy się data nagrania
        assert_eq!(
            run(rows(), &known, false, &old).0,
            [("a".to_string(), NOW - 200 * DAY)]
        );
    }

    #[test]
    fn an_announced_album_waits_for_its_day() {
        let (found, asked) = run(
            vec![row("soon", 2025), row("b", 2025)],
            &[("b", NOW - 90 * DAY)],
            true,
            &[("soon", None)],
        );
        assert_eq!(asked, ["soon"]);
        assert!(found.is_empty());
    }

    #[test]
    fn unfollowing_takes_the_releases_and_telling_happens_once() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        let artist = |id: &str| Followed {
            id: id.into(),
            name: format!("Band {id}"),
        };
        let (a, b) = (artist("UC1"), artist("UC2"));
        follow(&c, &[a.clone(), b.clone()]).unwrap();
        save(&c, &a, &[(row("x", 2025), NOW - DAY)], NOW).unwrap();
        save(&c, &b, &[(row("y", 2025), NOW)], NOW).unwrap();
        let ids = |since, untold| -> Vec<String> {
            let rows = list(&c, since, untold).unwrap();
            rows.iter()
                .map(|r| {
                    format!(
                        "{} {}",
                        r["id"].as_str().unwrap(),
                        r["artist"].as_str().unwrap()
                    )
                })
                .collect()
        };
        assert_eq!(ids(0, true), ["y Band UC2", "x Band UC1"]);
        all_told(&c).unwrap();
        assert!(ids(0, true).is_empty());
        follow(&c, &[b]).unwrap();
        assert_eq!(ids(0, false), ["y Band UC2"]);
        let left: i64 = c
            .query_row("SELECT count(*) FROM followed", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 1);
    }

    #[test]
    fn several_releases_make_one_message() {
        let words = Words {
            one: "New from {artist}".into(),
            many: "{n} new releases".into(),
        };
        let r = |t: &str, a: &str| json!({ "title": t, "artist": a });
        assert_eq!(message(&[], &words), None);
        assert_eq!(
            message(&[r("First", "Band $1")], &words),
            Some(("First".into(), "New from Band $1".into()))
        );
        assert_eq!(
            message(
                &[r("First", "A"), r("Second", "B"), r("Third", "A")],
                &words
            ),
            Some(("3 new releases".into(), "A, B".into()))
        );
    }
}
