// Ulubione okna natywnego jak useRatings i useFavoritesSave: lista w favorites.json, serce utworu i polubienie na koncie.
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Playing};
use serde_json::Value;
use slint::ComponentHandle;
use std::cell::RefCell;
use std::collections::HashSet;
use zenith_player_lib as zp;

const MAX: usize = zp::prefs::FAVORITES_MAX_TRACKS;

#[derive(Default)]
struct St {
    list: Vec<Value>,
    // przed odczytem z dysku zapis skasowałby ulubione, więc serce czeka
    loaded: bool,
    track: Value,
    // bieżący utwór polubiony na koncie, a nie na liście z dysku
    account: bool,
    // kciuk w dół dla bieżącego utworu, z konta albo dany przed chwilą
    down: bool,
    // oceny w dół z bazy i z konta dla wtyczki skip-disliked (skipDisliked.ts)
    disliked: HashSet<String>,
    skips: u32,
    gen: u64,
}

impl St {
    fn has(&self, id: &str) -> bool {
        self.list.iter().any(|t| t["id"].as_str() == Some(id))
    }

    fn id(&self) -> &str {
        self.track["id"].as_str().unwrap_or("")
    }
}

thread_local! {
    static ST: RefCell<St> = RefCell::default();
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

fn show(w: &AppWindow) {
    let (id, on) = ST.with(|s| {
        let s = s.borrow();
        (s.id().to_string(), !s.id().is_empty() && (s.account || s.has(s.id())))
    });
    w.global::<Playing>().set_saved(on);
    w.global::<crate::ui::Now>().set_saved(on);
    // telefon z pilotem pokazuje to samo serce
    zp::remote_liked(&id, on);
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|x| *x.borrow_mut() = w.as_weak());
    zp::rt::spawn(async {
        let raw = zp::rt::spawn_blocking(zp::prefs::favorites_load)
            .await
            .unwrap_or_default();
        let list: Vec<Value> = serde_json::from_str(&raw).unwrap_or_default();
        let down = zp::rt::spawn_blocking(zp::db_disliked)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
        let _ = slint::invoke_from_event_loop(move || {
            ST.with(|s| {
                let mut s = s.borrow_mut();
                s.list = list;
                s.disliked.extend(down);
                s.loaded = true;
            });
            with_window(show);
            crate::library::favorites_changed();
        });
    });
}

/// Nowy utwór: serce z listy od razu, z konta po odpowiedzi YouTube.
pub fn on_track(w: &AppWindow, track: &Value) {
    let (id, gen) = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.track = track.clone();
        s.account = false;
        s.down = false;
        s.gen += 1;
        (s.id().to_string(), s.gen)
    });
    show(w);
    skip_if_disliked(&id);
    zp::rt::spawn(async move {
        let status = zp::innertube::like_status_native(id.clone()).await;
        if !matches!(status, Some("LIKE" | "DISLIKE")) {
            return;
        }
        let _ = slint::invoke_from_event_loop(move || {
            let fresh = ST.with(|s| {
                let mut s = s.borrow_mut();
                if s.gen == gen {
                    s.account = status == Some("LIKE");
                    s.down = status == Some("DISLIKE");
                }
                s.gen == gen
            });
            if !fresh {
                return;
            }
            with_window(show);
            // kciuk w dół dany na koncie poza Zenithem baza zna dopiero z tej odpowiedzi
            if status == Some("DISLIKE") {
                ST.with(|s| s.borrow_mut().disliked.insert(id.clone()));
                skip_if_disliked(&id);
            }
        });
    });
}

// kolejka z samymi ocenionymi w dół nie może przewijać się bez końca
const MAX_SKIPS: u32 = 10;

/// skipIfDisliked: utwór oceniony w dół od razu przechodzi do następnego, gdy wtyczka jest włączona.
fn skip_if_disliked(id: &str) {
    if !crate::settings::plugin_on("skip-disliked") {
        return;
    }
    let skip = ST.with(|s| {
        let mut s = s.borrow_mut();
        if !s.disliked.contains(id) {
            s.skips = 0;
            return false;
        }
        s.skips += 1;
        s.skips <= MAX_SKIPS
    });
    if skip {
        zp::tray_action("next");
    }
}

/// toggleDislike: Shift+L, zasobnik i pilot; kciuk w dół zdejmuje też serce.
pub fn toggle_dislike() {
    toggle_dislike_of(None);
}

/// Serce i kciuk dla utworu z menu utworu: grający ma też ocenę z konta, inne tylko tę z tego komputera.
pub fn rating(id: &str) -> (bool, bool) {
    ST.with(|s| {
        let s = s.borrow();
        let cur = !id.is_empty() && id == s.id();
        (s.has(id) || (cur && s.account), s.disliked.contains(id) || (cur && s.down))
    })
}

/// applyTrackRating z menu utworu: `None` to grający utwór.
pub fn toggle_dislike_of(pick: Option<&Value>) {
    let picked = ST.with(|s| {
        let mut s = s.borrow_mut();
        let track = pick.cloned().unwrap_or_else(|| s.track.clone());
        let id = track["id"].as_str().unwrap_or("").to_string();
        if id.is_empty() || !s.loaded {
            return None;
        }
        let cur = id == s.id();
        let down = !(s.disliked.contains(&id) || (cur && s.down));
        if cur {
            s.down = down;
            s.account = false;
        }
        if down {
            s.disliked.insert(id.clone());
        } else {
            s.disliked.remove(&id);
        }
        let had = s.has(&id);
        s.list.retain(|t| t["id"].as_str() != Some(&id));
        let body = had
            .then(|| serde_json::to_string(&s.list[..s.list.len().min(MAX)]).unwrap_or_default());
        let text = |k: &str| track[k].as_str().unwrap_or("").to_string();
        Some((id, down, text("title"), text("artist"), body, cur))
    });
    let Some((id, down, title, artist, body, cur)) = picked else {
        return;
    };
    with_window(show);
    crate::library::favorites_changed();
    toast::push_for(
        &tr(if down { "disliked" } else { "dislikeRemoved" }),
        Tone::Success,
        1800,
    );
    let rid = id.clone();
    zp::rt::spawn_blocking(move || {
        if let Err(e) = zp::db_rate(rid, if down { -1 } else { 0 }, title, artist) {
            zp::diag::warn(format!("[native] ocena: {e}"));
        }
        if let Some(body) = body {
            if zp::prefs::favorites_save(body).is_err() {
                let _ = slint::invoke_from_event_loop(|| {
                    toast::push(&tr("pmSaveFailed"), Tone::Error);
                });
            }
        }
    });
    let status = if down { "DISLIKE" } else { "INDIFFERENT" };
    let sync = zp::innertube::rate_status_native(id.clone(), status);
    zp::rt::spawn(async move {
        let Err(e) = sync.await else {
            return;
        };
        zp::diag::warn(format!("[native] kciuk w dół na koncie: {e}"));
        let key = if e.contains("session expired") {
            "sessionExpired"
        } else {
            "dislikeSyncFailed"
        };
        let _ = slint::invoke_from_event_loop(move || toast::push(&tr(key), Tone::Error));
    });
    // kciuk w dół dla utworu z listy nie przeskakuje tego, który właśnie gra
    if down && cur {
        ST.with(|s| s.borrow_mut().skips = 0);
        skip_if_disliked(&id);
    }
}

/// Track z applyTrackRating: tylko pola, które lista ulubionych pokazuje.
fn entry(t: &Value) -> Value {
    let mut o = serde_json::Map::new();
    o.insert("type".into(), "track".into());
    let keys = [
        "id",
        "title",
        "artist",
        "cover",
        "coverSmall",
        "coverLarge",
        "artistId",
        "albumId",
        "album",
        "explicit",
    ];
    for k in keys {
        if let Some(v) = t.get(k).filter(|v| !v.is_null()) {
            o.insert(k.into(), v.clone());
        }
    }
    Value::Object(o)
}

/// toggleSave: serce w odtwarzaczu, zasobnik, skrót globalny, `--like` i pilot.
pub fn toggle() {
    toggle_of(None);
}

/// Serce z menu utworu: `None` to grający utwór.
pub fn toggle_of(pick: Option<&Value>) {
    let picked = ST.with(|s| {
        let mut s = s.borrow_mut();
        let track = pick.cloned().unwrap_or_else(|| s.track.clone());
        let id = track["id"].as_str().unwrap_or("").to_string();
        if id.is_empty() || !s.loaded {
            return None;
        }
        let cur = id == s.id();
        let was = s.has(&id);
        let like = !((cur && s.account) || was);
        if cur {
            s.account = false;
        }
        if like {
            if cur {
                s.down = false;
            }
            s.disliked.remove(&id);
        }
        let note = if like {
            let full = s.list.len() >= MAX;
            let e = entry(&track);
            s.list.insert(0, e);
            Some(if full { "favsFull" } else { "addedToFavs" })
        } else if was {
            s.list.retain(|t| t["id"].as_str() != Some(&id));
            Some("removedFromFavs")
        } else {
            None
        };
        let body = note
            .map(|_| serde_json::to_string(&s.list[..s.list.len().min(MAX)]).unwrap_or_default());
        let text = |k: &str| track[k].as_str().unwrap_or("").to_string();
        Some((id, like, text("title"), text("artist"), note, body))
    });
    let Some((id, like, title, artist, note, body)) = picked else {
        return;
    };
    with_window(show);
    crate::library::favorites_changed();
    if let Some(k) = note {
        toast::push_for(&tr(k), Tone::Success, 1800);
    }
    let rating = i32::from(like);
    let (rid, title, artist) = (id.clone(), title, artist);
    zp::rt::spawn_blocking(move || {
        if let Err(e) = zp::db_rate(rid, rating, title, artist) {
            zp::diag::warn(format!("[native] ocena: {e}"));
        }
    });
    if let Some(body) = body {
        zp::rt::spawn(async move {
            let saved = zp::rt::spawn_blocking(move || zp::prefs::favorites_save(body)).await;
            if !matches!(saved, Ok(Ok(()))) {
                let _ = slint::invoke_from_event_loop(|| {
                    toast::push(&tr("pmSaveFailed"), Tone::Error);
                });
            }
        });
    }
    let sync = zp::innertube::rate_native(id, like);
    zp::rt::spawn(async move {
        let Err(e) = sync.await else {
            return;
        };
        zp::diag::warn(format!("[native] polubienie na koncie: {e}"));
        let key = if e.contains("session expired") {
            "sessionExpired"
        } else {
            "likeSyncFailed"
        };
        let _ = slint::invoke_from_event_loop(move || toast::push(&tr(key), Tone::Error));
    });
}

/// mergeFavoriteTracks: przeniesione polubione na początek listy, bez powtórek (przenoszenie bez konta).
pub fn merge(tracks: &[Value]) {
    let body = ST.with(|s| {
        let mut s = s.borrow_mut();
        if !s.loaded {
            return None;
        }
        let mut seen = HashSet::new();
        let fresh: Vec<Value> = tracks.iter().map(entry).collect();
        let all = std::mem::take(&mut s.list);
        s.list = fresh
            .into_iter()
            .chain(all)
            .filter(|t| t["id"].as_str().is_some_and(|id| !id.is_empty() && seen.insert(id.to_string())))
            .collect();
        Some(serde_json::to_string(&s.list[..s.list.len().min(MAX)]).unwrap_or_default())
    });
    with_window(show);
    crate::library::favorites_changed();
    let Some(body) = body else { return };
    zp::rt::spawn_blocking(move || {
        if zp::prefs::favorites_save(body).is_err() {
            let _ = slint::invoke_from_event_loop(|| toast::push(&tr("pmSaveFailed"), Tone::Error));
        }
    });
}

/// Ulubione zapisane na tym komputerze, od ostatnio dodanego (savedTracks).
pub fn list() -> Vec<Value> {
    ST.with(|s| s.borrow().list.clone())
}

/// applyTrackRating('INDIFFERENT') dla zaznaczonych w Ulubionych: jeden zapis listy, oceny na koncie po kolei.
pub fn unlike(tracks: &[Value]) {
    let ids: Vec<String> = tracks
        .iter()
        .filter_map(|t| t["id"].as_str().map(str::to_string))
        .collect();
    let body = ST.with(|s| {
        let mut s = s.borrow_mut();
        if !s.loaded {
            return None;
        }
        let before = s.list.len();
        s.list
            .retain(|t| !ids.iter().any(|id| t["id"].as_str() == Some(id)));
        if ids.iter().any(|id| id == s.id()) {
            s.account = false;
        }
        (s.list.len() != before)
            .then(|| serde_json::to_string(&s.list[..s.list.len().min(MAX)]).unwrap_or_default())
    });
    with_window(show);
    crate::library::favorites_changed();
    let rated: Vec<(String, String, String)> = tracks
        .iter()
        .map(|t| {
            let f = |k: &str| t[k].as_str().unwrap_or("").to_string();
            (f("id"), f("title"), f("artist"))
        })
        .collect();
    zp::rt::spawn_blocking(move || {
        for (id, title, artist) in rated {
            if let Err(e) = zp::db_rate(id, 0, title, artist) {
                zp::diag::warn(format!("[native] ocena: {e}"));
            }
        }
        if let Some(body) = body {
            if zp::prefs::favorites_save(body).is_err() {
                let _ = slint::invoke_from_event_loop(|| {
                    toast::push(&tr("pmSaveFailed"), Tone::Error);
                });
            }
        }
    });
    // setki ocen naraz YouTube odrzuca, więc idą jedna po drugiej
    zp::rt::spawn(async move {
        for id in ids {
            if let Err(e) = zp::innertube::rate_native(id, false).await {
                zp::diag::warn(format!("[native] polubienie na koncie: {e}"));
                let key = if e.contains("session expired") {
                    "sessionExpired"
                } else {
                    "likeSyncFailed"
                };
                let _ = slint::invoke_from_event_loop(move || toast::push(&tr(key), Tone::Error));
                return;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_keeps_only_list_fields() {
        let t = serde_json::json!({ "id": "a", "title": "T", "album": null, "durationSec": 3, "explicit": true });
        let e = entry(&t);
        assert_eq!(e["type"], "track");
        assert_eq!(e["explicit"], true);
        assert!(e.get("album").is_none() && e.get("durationSec").is_none());
    }
}
