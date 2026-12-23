//! Czego słuchają znajomi z Last.fm (też Libre.fm) i obserwowani z ListenBrainz: jedna półka Głównej.

use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const TTL: Duration = Duration::from_secs(5 * 60);
const MAX_AGE_S: i64 = 7 * 86_400;
const MAX_FRIENDS: usize = 24;
const MAX_ITEMS: usize = 16;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Heard {
    pub who: String,
    pub artist: String,
    pub title: String,
    /// Sekundy od epoki; None to utwór grający właśnie teraz.
    pub at: Option<i64>,
}

/// Najświeższe najpierw, każdy znajomy raz i ten sam utwór raz.
fn arrange(mut all: Vec<Heard>, now_s: i64) -> Vec<Heard> {
    all.retain(|h| h.at.is_none_or(|t| now_s - t < MAX_AGE_S));
    all.sort_by_key(|h| std::cmp::Reverse(h.at.unwrap_or(i64::MAX)));
    let mut out: Vec<Heard> = Vec::new();
    for h in all {
        let same = |o: &Heard| {
            o.who.eq_ignore_ascii_case(&h.who) || (o.title == h.title && o.artist == h.artist)
        };
        if !out.iter().any(same) {
            out.push(h);
        }
    }
    out.truncate(MAX_ITEMS);
    out
}

pub(crate) fn lastfm_names(v: &Value) -> Vec<String> {
    let one = |f: &Value| f["name"].as_str().map(str::to_string);
    match &v["friends"]["user"] {
        Value::Array(a) => a.iter().filter_map(one).take(MAX_FRIENDS).collect(),
        // jedyny znajomy przychodzi jako obiekt, nie lista
        f => one(f).into_iter().collect(),
    }
}

pub(crate) fn lastfm_heard(who: &str, v: &Value) -> Option<Heard> {
    let t = &v["recenttracks"]["track"];
    let t = if t.is_array() { &t[0] } else { t };
    let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_string);
    let now = t["@attr"]["nowplaying"] == "true";
    let at = t["date"]["uts"].as_str().and_then(|s| s.parse().ok());
    if !now && at.is_none() {
        return None;
    }
    Some(Heard {
        who: who.into(),
        artist: text(&t["artist"]["#text"]).or_else(|| text(&t["artist"]["name"]))?,
        title: text(&t["name"])?,
        at: if now { None } else { at },
    })
}

pub(crate) fn listenbrainz_heard(v: &Value) -> Vec<Heard> {
    let events = v["payload"]["events"].as_array();
    let one = |e: &Value| {
        let m = &e["metadata"]["track_metadata"];
        Some(Heard {
            who: e["user_name"].as_str()?.into(),
            artist: m["artist_name"].as_str()?.into(),
            title: m["track_name"].as_str()?.into(),
            at: Some(
                e["metadata"]["listened_at"]
                    .as_i64()
                    .or(e["created"].as_i64())?,
            ),
        })
    };
    events.into_iter().flatten().filter_map(one).collect()
}

fn ago(h: &Heard, now_s: i64) -> String {
    let texts = crate::i18n::current();
    let Some(at) = h.at else {
        return texts.get("friendsNow").to_string();
    };
    let min = ((now_s - at) / 60).max(1);
    let (key, n) = match min {
        0..60 => ("friendsMin", min),
        60..1440 => ("friendsHour", min / 60),
        _ => ("friendsDay", min / 1440),
    };
    texts.get(key).replace("{n}", &n.to_string())
}

type Row = Mutex<Option<(Instant, Option<Value>)>>;
static ROW: Row = Mutex::new(None);

/// Półka z ostatnich 5 minut bez sieci; None, gdy trzeba pytać.
pub fn friends_ready() -> Option<Option<Value>> {
    let row = ROW.lock().unwrap_or_else(|e| e.into_inner());
    let (at, section) = row.as_ref()?;
    (at.elapsed() < TTL).then(|| section.clone())
}

pub async fn friends_section() -> Option<Value> {
    if let Some(ready) = friends_ready() {
        return ready;
    }
    let (fm, lb) = futures_util::join!(crate::lastfm::friends(), crate::listenbrainz::following());
    let mut all = Vec::new();
    let mut failed = false;
    for r in [fm, lb] {
        match r {
            Ok(h) => all.extend(h),
            Err(e) => {
                failed = true;
                crate::diag::warn(format!("[friends] {e}"));
            }
        }
    }
    let now_s = crate::db::now_ms() / 1000;
    let heard = arrange(all, now_s);
    let mut items: Vec<Value> = Vec::new();
    for four in heard.chunks(4) {
        let found = four
            .iter()
            .map(|h| crate::innertube::song_by(&h.artist, &h.title));
        let found = futures_util::future::join_all(found).await;
        for (h, t) in four.iter().zip(found) {
            if let Some(mut t) = t {
                t["note"] = json!(format!("{}, {}", h.who, ago(h, now_s)));
                items.push(t);
            }
        }
    }
    let title = crate::i18n::current().get("friendsRow").to_string();
    let section = (!items.is_empty()).then(|| json!({ "title": title, "items": items }));
    if !failed || section.is_some() {
        *ROW.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), section.clone()));
    }
    section
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(who: &str, title: &str, at: Option<i64>) -> Heard {
        Heard {
            who: who.into(),
            artist: "A".into(),
            title: title.into(),
            at,
        }
    }

    #[test]
    fn newest_first_one_song_per_friend_and_nothing_old() {
        let now = 1_000_000;
        let all = vec![
            heard("Ola", "Stare", Some(now - 8 * 86_400)),
            heard("Ola", "Jedno", Some(now - 600)),
            heard("ola", "Drugie", Some(now - 60)),
            heard("Jan", "Teraz", None),
            heard("Ewa", "Drugie", Some(now - 90)),
        ];
        let got: Vec<_> = arrange(all, now)
            .into_iter()
            .map(|h| (h.who, h.title))
            .collect();
        assert_eq!(
            got,
            [
                ("Jan".into(), "Teraz".into()),
                ("ola".into(), "Drugie".to_string())
            ]
        );
    }

    #[test]
    fn lastfm_answers_in_both_shapes() {
        let many = json!({ "friends": { "user": [{ "name": "a" }, { "name": "b" }] } });
        let single = json!({ "friends": { "user": { "name": "a" } } });
        assert_eq!(
            (lastfm_names(&many).len(), lastfm_names(&single)),
            (2, vec!["a".to_string()])
        );
        let now = json!({ "recenttracks": { "track": [
            { "artist": { "#text": "X" }, "name": "Y", "@attr": { "nowplaying": "true" } },
            { "artist": { "#text": "X" }, "name": "Z", "date": { "uts": "5" } },
        ] } });
        assert_eq!(
            lastfm_heard("a", &now).map(|h| (h.title, h.at)),
            Some(("Y".into(), None))
        );
        let old = json!({ "recenttracks": { "track": { "artist": { "#text": "X" }, "name": "Z", "date": { "uts": "5" } } } });
        assert_eq!(lastfm_heard("a", &old).and_then(|h| h.at), Some(5));
        assert_eq!(
            lastfm_heard("a", &json!({ "recenttracks": { "track": [] } })),
            None
        );
    }

    #[test]
    fn listenbrainz_feed_gives_the_listener_and_the_song() {
        let v = json!({ "payload": { "events": [
            { "user_name": "r", "created": 9, "metadata": { "listened_at": 7, "track_metadata": { "artist_name": "X", "track_name": "Y" } } },
            { "user_name": "bez utworu", "created": 9, "metadata": {} },
        ] } });
        let h = listenbrainz_heard(&v);
        assert_eq!((h.len(), h[0].who.as_str(), h[0].at), (1, "r", Some(7)));
    }
}
