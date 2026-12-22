use super::*;
use crate::spotify_catalog as catalog;

// tyle następnych utworów dostaje odpowiednik z wyprzedzeniem, więc seria „następny” nie czeka na wyszukiwarkę
const AHEAD: usize = 5;
static BUSY: AtomicBool = AtomicBool::new(false);

/// Id, pod którym zagra pozycja `i`: utwór ze Spotify podmienia się w kolejce na dopasowany z YouTube Music.
/// None, gdy nie ma odpowiednika albo nie ma jak go poszukać.
pub(super) async fn settle(i: usize) -> Option<String> {
    let track = h(|h| h.plan["queue"][i].clone());
    let id = track["id"].as_str()?.to_string();
    if !catalog::is_id(&id) {
        return Some(id);
    }
    let found = match catalog::youtube(&track).await {
        Ok(found) => found?,
        Err(e) => {
            crate::diag::warn(format!("[spotify] dopasowanie: {e}"));
            return None;
        }
    };
    h(|h| {
        if swap(&mut h.plan, &id, &found) {
            h.queue_rev += 1;
        }
    });
    found["id"].as_str().map(String::from)
}

/// Podmienia każde wystąpienie `id`; pozycja mogła się przesunąć, zanim przyszedł odpowiednik.
pub(super) fn swap(plan: &mut Value, id: &str, found: &Value) -> bool {
    let mut any = false;
    for t in plan["queue"].as_array_mut().into_iter().flatten() {
        if t["id"] != id {
            continue;
        }
        let mut new = found.clone();
        for k in ["added", "similar", "suggested"] {
            if t[k] == true {
                new[k] = true.into();
            }
        }
        // nagranie wstawione za teledysk dalej pochodzi z tego samego utworu Spotify
        if t["spotify"].is_string() && new["spotify"].is_null() {
            new["spotify"] = t["spotify"].clone();
        }
        *t = new;
        any = true;
    }
    any
}

fn waiting(plan: &Value, clips: bool, missing: impl Fn(&str) -> bool) -> Vec<usize> {
    let cur = index(plan);
    let next = std::iter::successors(next_after(plan, cur), |i| next_after(plan, *i));
    next.take(AHEAD)
        .take_while(|i| *i != cur)
        .filter(|i| {
            let from = track_id(plan, *i).is_some_and(|id| catalog::is_id(&id) && !missing(&id));
            from || clips && clips::waits(&plan["queue"][*i])
        })
        .collect()
}

/// Podmienia w tle następne utwory ze Spotify i teledyski; true, gdy adresy następnych mają na to poczekać.
pub(super) fn settle_ahead(cur: usize) -> bool {
    let clips = clips::on();
    let todo = h(|h| waiting(&h.plan, clips, catalog::missing));
    if todo.is_empty() {
        return false;
    }
    if BUSY.swap(true, Ordering::SeqCst) {
        return true;
    }
    crate::rt::spawn(async move {
        let mut done = true;
        for i in todo {
            let known = || h(|h| track_id(&h.plan, i)).is_none_or(|id| catalog::missing(&id));
            done = h(|h| index(&h.plan)) == cur && (clips::settle(i).await.is_some() || known());
            if !done {
                break;
            }
        }
        BUSY.store(false, Ordering::SeqCst);
        // następne tyknięcie weźmie się za adresy; po błędzie sieci nic nie pyta aż do zmiany utworu
        if done {
            *WARM.lock().unwrap_or_else(|p| p.into_inner()) = (u64::MAX, 0);
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_match_takes_the_place_of_the_spotify_track() {
        let sp = |n: u32| json!({ "id": format!("spotify:track:{n}"), "added": n == 2 });
        let mut plan = json!({ "queue": [{ "id": "yt" }, sp(1), sp(2), sp(3), sp(2)], "index": 0 });
        let missing = |id: &str| id.ends_with('3');
        assert_eq!(waiting(&plan, false, missing), [1, 2, 4]);
        let found = json!({ "id": "K4DyBUG242c", "spotify": "spotify:track:2" });
        assert!(swap(&mut plan, "spotify:track:2", &found));
        assert!(!swap(&mut plan, "spotify:track:2", &found));
        assert_eq!(plan["queue"][2]["id"], "K4DyBUG242c");
        assert_eq!(
            (&plan["queue"][2]["added"], &plan["queue"][1]["id"]),
            (&json!(true), &json!("spotify:track:1"))
        );
        let song = json!({ "id": "9bZkp7q19f0" });
        assert!(swap(&mut plan, "K4DyBUG242c", &song));
        assert_eq!(plan["queue"][2]["spotify"], "spotify:track:2");
        assert_eq!(waiting(&plan, false, missing), [1]);
        plan["queue"][3] = json!({ "id": "4NRXx6U8ABQ", "clip": true });
        assert_eq!(waiting(&plan, false, missing), [1]);
        assert_eq!(waiting(&plan, true, missing), [1, 3]);
    }
}
