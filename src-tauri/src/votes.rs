// Wtyczka „dislike-count”: szacunek ocen z Return YouTube Dislike; serwer dostaje samo id utworu.
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;

/// Polubienia i łapki w dół.
pub type Votes = (f64, f64);

static CACHE: Mutex<Option<HashMap<String, Option<Votes>>>> = Mutex::new(None);

fn parse(v: &Value) -> Option<Votes> {
    let count = |k: &str| v[k].as_f64().filter(|n| *n >= 0.0);
    Some((count("likes")?, count("dislikes")?))
}

/// None dla pliku z dysku, bez sieci albo gdy serwer nie zna filmu.
pub async fn votes(id: &str) -> Option<Votes> {
    if !crate::downloads::valid_id(id) || crate::local_files::is_local_id(id) {
        return None;
    }
    let hit = |m: &Option<HashMap<_, _>>| m.as_ref().and_then(|m| m.get(id).copied());
    if let Some(v) = hit(&CACHE.lock().unwrap_or_else(|p| p.into_inner())) {
        return v;
    }
    let http = crate::player::client("", 10, true)?;
    let url = format!("https://returnyoutubedislikeapi.com/votes?videoId={id}");
    // brak sieci nie trafia do pamięci, żeby powrót do utworu spróbował jeszcze raz
    let r = http.get(url).send().await.ok()?;
    let v = match r.status().is_success() {
        true => parse(&serde_json::from_slice(&crate::rules::body(r, 1 << 20).await.ok()?).ok()?),
        false => None,
    };
    let mut c = CACHE.lock().unwrap_or_else(|p| p.into_inner());
    let m = c.get_or_insert_default();
    if m.len() > 200 {
        m.clear();
    }
    m.insert(id.to_string(), v);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_two_sane_numbers_count() {
        assert_eq!(
            parse(&json!({ "likes": 10, "dislikes": 2 })),
            Some((10.0, 2.0))
        );
        assert_eq!(parse(&json!({ "likes": 10 })), None);
        assert_eq!(parse(&json!({ "likes": -1, "dislikes": 2 })), None);
        assert_eq!(parse(&json!("error")), None);
    }

    #[tokio::test]
    async fn a_local_file_never_leaves_the_computer() {
        assert_eq!(votes("local:/music/a.flac").await, None);
    }
}
