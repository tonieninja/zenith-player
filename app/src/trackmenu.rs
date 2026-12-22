// Menu utworu (TrackMenu.tsx) pod prawym przyciskiem: wiersze, karty, kolejka, „Dalej”, „Podobne” i okładka Co gra.
use crate::menu::SEP;
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Lib, MenuItem, Nav, Queue, TrackCtx};
use serde_json::{json, Value};
use slint::{ComponentHandle, SharedString};
use zenith_player_lib::native_audio::{self as na, headless};
use zenith_player_lib::{self as zp, filters, innertube, prefs};

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

/// Utwór, a nie wykonawca, album czy lista: tylko on ma menu utworu.
pub fn is_track(t: &Value) -> bool {
    t["type"] == "track" || crate::playerview::video_id(t["id"].as_str().unwrap_or(""))
}

/// trackLink: link do utworu, z `&t=` od pełnej sekundy; id z YouTube nie ma znaków do kodowania.
fn link(id: &str, at: Option<f64>) -> String {
    let url = format!("https://music.youtube.com/watch?v={id}");
    match at.map(f64::floor).filter(|t| *t > 0.0) {
        Some(t) => format!("{url}&t={t}"),
        None => url,
    }
}

pub(crate) fn clock(sec: f64) -> String {
    let t = sec.max(0.0) as u64;
    match t / 3600 {
        0 => format!("{}:{:02}", t / 60, t % 60),
        h => format!("{h}:{:02}:{:02}", t / 60 % 60, t % 60),
    }
}

/// Pierwszy wykonawca bez dopisków po „ • ” i bez gości po przecinku albo „&”.
fn first_artist(t: &Value) -> String {
    let a = s(t, "artist");
    let main = a.split(" • ").next().unwrap_or("");
    main.split([',']).next().unwrap_or("").split(" & ").next().unwrap_or("").trim().to_string()
}

pub fn install(w: &AppWindow) {
    let weak = w.as_weak();
    w.global::<TrackCtx>().on_open(move |src, i, j, x, y| {
        let Some(w) = weak.upgrade() else { return };
        let (i, j) = (i.max(0) as usize, j.max(0) as usize);
        let track = match src.as_str() {
            "results" => crate::results::track_at(i),
            "home" => crate::home::track_at(i, j),
            "explore" => crate::explore::track_at(i, j),
            "browse" => crate::browse::track_at(i, j),
            "browse-top" => crate::browse::top_at(i),
            "collection" => crate::collection::track_at(i),
            "suggested" => crate::collection::suggested_at(i),
            "library" => crate::library::track_at(i),
            "queue" => headless::with_queue(|q, _| q.get(i).cloned()),
            "up" => crate::playerview::up_at(i),
            "related" => crate::playerview::related_at(i),
            "now" => Some(headless::current_track()),
            _ => None,
        };
        if let Some(t) = track.filter(|t| !s(t, "id").is_empty() && is_track(t)) {
            open(&w, t, src.as_str(), i, [x, y, 0.0, 0.0]);
        }
    });
}

fn item(key: &str, section: &str, label: String) -> MenuItem {
    MenuItem {
        key: key.into(),
        section: section.into(),
        label: label.into(),
        hint: SharedString::new(),
        mark: false,
        danger: false,
    }
}

fn open(w: &AppWindow, t: Value, src: &str, i: usize, anchor: [f32; 4]) {
    let id = s(&t, "id");
    let yt = crate::playerview::video_id(&id);
    let episode = crate::episode::is_episode(&t);
    let uploaded = !t["upload"].is_null();
    let current = id == s(&headless::current_track(), "id");
    let at = (src == "now").then(|| na::zaudio_snapshot().t);
    let list = match src {
        "collection" => crate::collection::list_ref(),
        "library" => crate::library::list_ref(),
        _ => None,
    };
    let selectable = src == "queue" || src == "library";
    let downloads = src == "library" && crate::library::on_downloads();
    let (liked, disliked) = crate::favorites::rating(&id);
    let mut items = Vec::new();
    if selectable {
        items.push(item("select", "", tr("ctxSelect")));
    }
    items.push(item("next", "", tr("ctxPlayNext")));
    items.push(item("queue", "", tr("ctxAddToQueue")));
    if episode {
        items.push(item("later", "", tr("ctxSaveForLater")));
    }
    if yt && !episode && !uploaded {
        items.push(item("radio", "", tr("ctxRadio")));
    }
    items.push(item("like", "", tr(if liked { "ctxRemoveFav" } else { "save" })));
    if yt {
        items.push(item("dislike", "", tr(if disliked { "removeDislike" } else { "dislikeTrack" })));
    }
    if !s(&t, "historyToken").is_empty() {
        items.push(item("history", "", tr("historyRemove")));
    }
    let removal = match src {
        "collection" => crate::collection::remove_label(),
        "library" => crate::library::remove_label(),
        _ => None,
    };
    if let Some(label) = removal {
        items.push(item("remove-here", "", label));
    }
    if uploaded {
        items.push(item("upload-delete", "", tr("upDelete")));
    }
    if list.is_some() {
        items.push(item("hide-here", "", tr("ctxHideHere")));
    }
    items.push(item("hide-all", "", tr("ctxHideEverywhere")));
    if !s(&t, "artist").is_empty() {
        items.push(item("block", "", tr("ctxBlockArtist")));
    }
    if !episode || !s(&t, "show").is_empty() {
        items.push(item("artist", "", tr(if episode { "ctxGoToPodcast" } else { "ctxGoToArtist" })));
    }
    if !episode && (!s(&t, "albumId").is_empty() || yt) {
        items.push(item("album", "", tr("ctxGoToAlbum")));
    }
    if current {
        items.push(item("nerd", SEP, tr("nerdStats")));
    }
    // wgranego pliku nie otworzy nikt poza właścicielem konta
    if yt && !uploaded {
        items.push(item("link", SEP, tr("ctxCopyLink")));
        if let Some(sec) = at {
            items.push(item("link-at", SEP, tr("ctxCopyLinkAt").replace("{time}", &clock(sec))));
        }
    }
    if current {
        items.push(item("share", SEP, tr("shareCard")));
    }
    let any = crate::playerview::track_id(&id);
    if any {
        items.push(item("tweak", SEP, tr("tweakTitle")));
    }
    let scrobbles = crate::settings::plugin_on("lastfm-scrobbler") || crate::settings::plugin_on("listenbrainz-scrobbler");
    if any && scrobbles {
        items.push(item("scrobble", SEP, tr("scrobbleFix")));
    }
    if downloads {
        items.push(item("export", SEP, tr("dlExportOne")));
    } else if yt {
        items.push(item("download", SEP, tr("ctxDownload")));
    }
    if yt && !episode && !uploaded {
        items.push(item("credits", SEP, tr("ctxCredits")));
    }
    if any {
        items.push(item("tags", SEP, tr("ctxTags")));
    }
    if crate::playerview::local_id(&id) {
        items.push(item("file-tags", SEP, tr("fileTags")));
    }
    // jak w TrackMenu: najpierw kolekcje, pod nimi listy konta z „Zarządzaj playlistami”
    let (cols, lists): (Vec<MenuItem>, Vec<MenuItem>) = crate::library::add_items(std::slice::from_ref(&t))
        .into_iter()
        .partition(|m| m.key.starts_with("collection:"));
    let sec_cols = tr("ctxCollections").to_uppercase();
    let sec_lists = tr("ctxAddToPlaylist").to_uppercase();
    let names: Vec<(String, String)> = lists.iter().map(|m| (m.key.to_string(), m.label.to_string())).collect();
    items.extend(cols.into_iter().map(|m| MenuItem { section: sec_cols.as_str().into(), ..m }));
    if lists.is_empty() {
        items.push(item("", &sec_lists, tr("ctxNoPlaylists")));
    }
    items.extend(lists.into_iter().map(|m| MenuItem { section: sec_lists.as_str().into(), ..m }));
    if w.global::<Nav>().get_authed() {
        items.push(item("pm", &sec_lists, tr("pmOpen")));
    }
    let from_queue = src == "queue";
    let from_collection = src == "collection";
    // ctxPick: dodanie do listy zostawia menu otwarte, z ptaszkiem przy niej
    let keys: Vec<String> = names.iter().map(|n| n.0.clone()).collect();
    let pick = move |k: &str| k.starts_with("collection:") && k != "collection:new" || keys.iter().any(|x| x == k);
    crate::menu::open_keeping(w, "track", anchor, items, pick, move |w, key| {
        match key {
            "" => {}
            "select" if from_queue => w.global::<Queue>().invoke_select(i as i32, true, false),
            "select" => w.global::<Lib>().invoke_select(i as i32, true, false),
            "next" | "queue" => enqueue(&t, key == "next"),
            "later" => later(w, &t),
            "radio" if id == s(&headless::current_track(), "id") => radio_here(&t),
            "radio" => radio(&t),
            "like" => crate::favorites::toggle_of(Some(&t)),
            "dislike" => crate::favorites::toggle_dislike_of(Some(&t)),
            "history" => crate::library::remove_history(vec![t.clone()]),
            "upload-delete" => crate::library::ask_uploads(w, vec![t.clone()]),
            "remove-here" if from_collection => crate::collection::remove_tracks(vec![t.clone()]),
            "remove-here" => crate::library::remove_tracks(w, vec![t.clone()]),
            "hide-here" => hide(&t, list.clone()),
            "hide-all" => hide(&t, None),
            "block" => crate::blocklist::block_of(&t),
            "artist" => go_artist(&t),
            "album" => go_album(&t),
            "nerd" => crate::nerd::toggle(w),
            "link" => crate::collection::copy_link(&link(&id, None)),
            "link-at" => crate::collection::copy_link(&link(&id, at)),
            "download" => crate::downloads::add(&t),
            "export" => crate::downloads::export(vec![id.clone()]),
            "share" => crate::form::share(w),
            "tweak" => crate::form::tweak(w, &t),
            "scrobble" => crate::form::scrobble(w, &t),
            "credits" => crate::form::credits(w, &t),
            "tags" => crate::form::tags(w, &t),
            "file-tags" => crate::form::file_tags(w, &t),
            "pm" => crate::playlists::open(),
            // shortcut: ptaszek od razu, a nie po udanym zapisie jak w ctxPick; błąd i tak pokazuje toast
            _ if key != "collection:new" && !crate::menu::mark(w, key) => {}
            _ => {
                let name = names.iter().find(|n| n.0 == key).map(|n| n.1.clone()).unwrap_or_default();
                crate::library::add_chosen(w, key, &name, vec![t.clone()]);
            }
        }
    });
}

/// insertTrack: pusta kolejka nie ma „po bieżącym”, więc utwór po prostu zaczyna grać, bez komunikatu.
fn enqueue(t: &Value, next: bool) {
    if zp::together::propose(t) {
        toast::push_for(&tr("togetherSent").replace("{title}", &s(t, "title")), Tone::Success, 2200);
        return;
    }
    let empty = headless::with_queue(|q, _| q.is_empty());
    headless::insert_track(t, next);
    crate::player::poke();
    if !empty {
        let key = if next { "ctxQueuedNext" } else { "ctxQueued" };
        toast::push_for(&tr(key).replace("{title}", &s(t, "title")), Tone::Success, 2200);
    }
}

/// saveForLater: z kontem lista „Zapisz na później” (SE), bez konta kolekcja o tej nazwie.
fn later(w: &AppWindow, t: &Value) {
    let t = t.clone();
    crate::episode::remember(&t, crate::episode::start(&s(&t, "id")), 0.0);
    if !w.global::<Nav>().get_authed() {
        let name = tr("episodesLater");
        // saveForLater nie zapamiętuje tej kolekcji jako ostatniego celu „Dodaj do”
        if let Some(id) = crate::library::collection_id(&name) {
            return crate::library::add_to_collection(id, name, vec![t], None);
        }
        let made = name.clone();
        let task = zp::rt::spawn_blocking(move || zp::lib_collection_save(None, made, None));
        let _ = slint::spawn_local(async move {
            match task.await.map_err(|e| e.to_string()).and_then(|r| r) {
                Ok(id) => crate::library::add_to_collection(id, name, vec![t], None),
                Err(e) => toast::push(&toast::error_text(&e), Tone::Error),
            }
        });
        return;
    }
    let body = json!({
        "playlistId": "SE",
        "actions": [{ "action": "ACTION_ADD_VIDEO", "addedVideoId": s(&t, "id") }],
    });
    let task = zp::rt::spawn(innertube::action_native("browse/edit_playlist".into(), body));
    let _ = slint::spawn_local(async move {
        match task.await.map_err(|e| e.to_string()).and_then(|r| r) {
            Ok(_) => toast::push(&tr("episodeSaved"), Tone::Success),
            Err(e) => toast::push(&toast::error_text(&e), Tone::Error),
        }
    });
}

/// startFromVideo: radio od tego utworu gra od razu, a lista radia staje się kolejką.
fn radio(t: &Value) {
    let id = s(t, "id");
    let task = zp::rt::spawn(innertube::radio_native(id.clone(), true, None));
    let _ = slint::spawn_local(async move {
        let list: Vec<Value> = match task.await {
            Ok(Ok(v)) => v.as_array().cloned().unwrap_or_default(),
            _ => Vec::new(),
        };
        match list.iter().find(|x| x["id"] == id.as_str()).or(list.first()).cloned() {
            Some(seed) => {
                crate::play::tracks(&seed, &list, None);
                crate::radio::load(&s(&seed, "id"), None);
            }
            None => toast::push(&tr("radioFailed"), Tone::Error),
        }
    });
}

/// startRadio dla grającego: radio zastępuje resztę kolejki, utwór gra dalej.
fn radio_here(t: &Value) {
    let (id, title) = (s(t, "id"), s(t, "title"));
    let task = zp::rt::spawn(innertube::radio_native(id.clone(), false, None));
    let _ = slint::spawn_local(async move {
        let list: Vec<Value> = match task.await {
            Ok(Ok(v)) => v.as_array().cloned().unwrap_or_default(),
            _ => Vec::new(),
        };
        if list.is_empty() {
            return toast::push(&tr("radioFailed"), Tone::Error);
        }
        // w międzyczasie zagrało coś innego: radio tamtego nikomu się już nie przyda
        if s(&headless::current_track(), "id") != id {
            return;
        }
        crate::queue::radio_here(list);
        crate::radio::reset();
        crate::radio::load(&id, None);
        toast::push(&tr("radioStarted").replace("{title}", &title), Tone::Success);
    });
}

/// hideTrack: ukryty wszędzie albo tylko w liście `list` (id bez VL i tytuł).
fn hide(t: &Value, list: Option<(String, String)>) {
    let mut all: Vec<Value> = prefs::value(filters::HIDDEN_KEY)
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default();
    let mut e = json!({ "id": s(t, "id"), "title": s(t, "title"), "artist": s(t, "artist") });
    if let Some((id, title)) = list {
        e["in"] = id.into();
        e["inTitle"] = title.into();
    }
    all.retain(|h| !(h["id"] == e["id"] && h["in"] == e["in"]));
    all.push(e);
    prefs::put(filters::HIDDEN_KEY, &serde_json::to_string(&all).unwrap_or_default());
    crate::filters_changed();
}

/// openTrackArtist: odcinek prowadzi do audycji, utwór do strony pierwszego wykonawcy.
pub fn go_artist(t: &Value) {
    let show = s(t, "show");
    if !show.is_empty() {
        let page = json!({
            "id": show, "type": "podcast", "title": s(t, "artist"), "artist": "",
            "cover": t["cover"], "coverSmall": t["coverSmall"], "coverLarge": t["coverLarge"],
        });
        return crate::play::item(&page, &[], "", false);
    }
    let name = first_artist(t);
    let open = move |aid: String| {
        let page = json!({ "id": aid, "type": "artist", "title": name, "artist": "", "cover": "" });
        crate::play::item(&page, &[], "", false);
    };
    let known = s(t, "artistId");
    if !known.is_empty() {
        return open(known);
    }
    let task = zp::rt::spawn(innertube::track_refs_native(s(t, "id")));
    let _ = slint::spawn_local(async move {
        if let Ok(Ok(r)) = task.await {
            if let Some(aid) = r["artistId"].as_str().filter(|a| !a.is_empty()) {
                open(aid.to_string());
            }
        }
    });
}

/// openTrackAlbum: wiersze z list i półek często nie niosą albumu, podaje go dopiero odpowiedź next.
fn go_album(t: &Value) {
    let base = json!({
        "type": "album",
        "artist": s(t, "artist").split(" • ").next().unwrap_or(""),
        "cover": t["cover"], "coverSmall": t["coverSmall"], "coverLarge": t["coverLarge"],
    });
    let open = move |aid: String, title: String| {
        let mut page = base.clone();
        page["id"] = aid.into();
        page["title"] = title.into();
        crate::play::item(&page, &[], "", false);
    };
    let known = s(t, "albumId");
    if !known.is_empty() {
        return open(known, s(t, "album"));
    }
    let task = zp::rt::spawn(innertube::track_refs_native(s(t, "id")));
    let _ = slint::spawn_local(async move {
        match task.await {
            Ok(Ok(r)) if r["albumId"].as_str().is_some_and(|a| !a.is_empty()) => open(s(&r, "albumId"), s(&r, "album")),
            _ => toast::push(&tr("ctxAlbumNotFound"), Tone::Info),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_names_follow_track_link_and_open_track_artist() {
        assert_eq!(link("abc-_123456", None), "https://music.youtube.com/watch?v=abc-_123456");
        assert_eq!(link("abc-_123456", Some(75.9)), "https://music.youtube.com/watch?v=abc-_123456&t=75");
        assert_eq!(link("abc-_123456", Some(0.4)), "https://music.youtube.com/watch?v=abc-_123456");
        assert_eq!(clock(75.0), "1:15");
        assert_eq!(clock(3725.0), "1:02:05");
        let t = json!({ "artist": "Simon & Garfunkel, Ann • 3M plays" });
        assert_eq!(first_artist(&t), "Simon");
        assert!(is_track(&json!({ "id": "abc-_123456" })));
        assert!(!is_track(&json!({ "id": "UCabc", "type": "artist" })));
    }
}
