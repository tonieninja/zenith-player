//! „Utwory zamiast teledysków”: oficjalny teledysk w kolejce ustępuje nagraniu z albumu.
use std::collections::HashMap;

use super::*;

// dłużej kliknięty utwór nie może czekać; wtedy gra teledysk
const WAIT: Duration = Duration::from_secs(2);

/// Znalezione nagrania; None przy teledysku, który swojego nie ma.
fn known<R>(f: impl FnOnce(&mut HashMap<String, Option<Value>>) -> R) -> R {
    static KNOWN: Mutex<Option<HashMap<String, Option<Value>>>> = Mutex::new(None);
    let mut g = KNOWN.lock().unwrap_or_else(|p| p.into_inner());
    f(g.get_or_insert_default())
}

/// Przy włączonym „Wideo” ktoś chce właśnie teledysku.
pub(super) fn on() -> bool {
    let is = |k: &str| crate::prefs::value(k).as_deref() == Some("1");
    is("zenith_songs_first") && !crate::prefs::plugin_on("music-video")
}

pub(super) fn waits(t: &Value) -> bool {
    t["clip"] == true && !known(|k| k.contains_key(t["id"].as_str().unwrap_or("")))
}

async fn song(t: &Value) -> Option<Value> {
    if t["clip"] != true || !on() {
        return None;
    }
    let s = |k: &str| t[k].as_str().unwrap_or("").to_string();
    let id = s("id");
    if let Some(k) = known(|k| k.get(&id).cloned()) {
        return k;
    }
    let secs = t["durationSec"].as_f64();
    let ask = crate::innertube::song_twin_native(id.clone(), s("title"), s("artist"), secs);
    let found = tokio::time::timeout(WAIT, ask).await.ok()?.ok()?;
    known(|k| {
        if k.len() > 500 {
            k.clear();
        }
        k.insert(id, found.clone());
    });
    found
}

/// Id, pod którym zagra pozycja `i`: po podmianie utworu ze Spotify i teledysku na nagranie.
pub(super) async fn settle(i: usize) -> Option<String> {
    let id = spotify::settle(i).await?;
    let track = h(|h| h.plan["queue"][i].clone());
    let Some(found) = song(&track).await.filter(|_| track["id"] == id.as_str()) else {
        return Some(id);
    };
    h(|h| {
        if spotify::swap(&mut h.plan, &id, &found) {
            h.queue_rev += 1;
        }
    });
    found["id"].as_str().map(String::from)
}
