// Menu pod prawym przyciskiem na karcie wykonawcy, albumu, listy i podcastu.
use crate::menu::SEP;
use crate::toast::{self, Tone};
use crate::trackmenu::item;
use crate::ui::AppWindow;
use serde_json::{json, Value};
use slint::ComponentHandle;
use zenith_player_lib as zp;

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

/// Id listy, którą YouTube zapisuje i z której układa radio; karta albumu ma zamiast niego id strony.
fn list_id(id: &str) -> Option<&str> {
    let id = id.strip_prefix("VL").unwrap_or(id);
    ["PL", "OLAK5uy", "RDCLAK"].iter().any(|p| id.starts_with(p)).then_some(id)
}

/// Adres w YouTube Music; strony z dysku, serwera i Spotify go nie mają.
fn link(id: &str) -> Option<String> {
    let id = id.strip_prefix("VL").unwrap_or(id);
    let tail = if id.starts_with("UC") {
        format!("channel/{id}")
    } else if id.starts_with("MPREb") {
        format!("browse/{id}")
    } else {
        let list = id.strip_prefix("MPSP").unwrap_or(id);
        list_id(list).or_else(|| list.starts_with("RD").then_some(list)).map(|l| format!("playlist?list={l}"))?
    };
    Some(format!("https://music.youtube.com/{tail}"))
}

/// Strona listy z utworami; karta zna tylko tytuł i okładkę.
fn page(card: &Value, f: impl FnOnce(Value) + 'static) {
    let task = zp::rt::spawn(crate::recs::collection(card.clone(), |_| ()));
    let _ = slint::spawn_local(async move {
        match task.await {
            Ok(Ok(p)) if p["items"].as_array().is_some_and(|l| !l.is_empty()) => f(p),
            _ => toast::push(&tr("playlistOpenFailed"), Tone::Error),
        }
    });
}

fn with_list_id(card: &Value, f: impl FnOnce(String) + 'static) {
    match list_id(s(card, "id")) {
        Some(id) => f(id.to_string()),
        None => page(card, move |p| match s(&p, "playlistId") {
            "" => toast::push(&tr("playlistOpenFailed"), Tone::Error),
            id => f(id.to_string()),
        }),
    }
}

fn save(id: String, on: bool, card: Value) {
    crate::collection::save(id, on, card, move |ok| {
        // zapis bez konta ma własny toast z „Zaloguj się”
        if ok && (!on || zp::innertube::native_signed_in()) {
            let key = if on { "addedToPlaylist" } else { "removedFromPlaylist" };
            toast::push(&tr(key).replace("{name}", &tr("library")), Tone::Success);
        }
        if ok && !on {
            crate::library::account_changed();
        }
    });
}

pub fn open(w: &AppWindow, src: &str, card: Value, anchor: [f32; 4]) {
    let (id, kind) = (s(&card, "id").to_string(), s(&card, "type").to_string());
    let person = kind == "artist" || kind == "profile";
    // wykonawca z dysku albo z serwera to po prostu lista jego utworów
    let own = id.starts_with(zp::media_server::PAGE) || id.starts_with(zp::LOCAL_PAGE);
    let artist = kind == "artist" && id.starts_with("UC");
    let list = !person || own;
    let podcast = kind == "podcast";
    let mut items = Vec::new();
    if list || artist {
        items.push(item("play", "", tr("play")));
    }
    if (list || artist) && !podcast {
        items.push(item("shuffle", "", tr("shuffle")));
    }
    if list {
        items.push(item("next", "", tr("ctxPlayNext")));
        items.push(item("queue", "", tr("ctxAddToQueue")));
        items.push(item("add", "", tr("ctxAddToPlaylist")));
    }
    if artist || (!podcast && (list_id(&id).is_some() || id.starts_with("MPREb"))) {
        items.push(item("radio", "", tr("artistRadio")));
    }
    let saved = crate::collection::guest_key(&id);
    let here = src == "library";
    // z biblioteki można tylko usunąć: z komputera to, co zapisał gość, z konta to, co na nim zapisane
    let gone = here && (saved.is_some() || crate::library::removable(&card));
    if (gone || !here) && (artist || list_id(&id).is_some() || id.starts_with("MPREb") || id.starts_with("MPSP")) {
        let key = match (artist, gone || saved.is_some()) {
            (true, false) => "subscribe",
            (true, true) => "unsubscribe",
            (false, false) => "saveToLibrary",
            (false, true) => "removeFromLibrary",
        };
        items.push(item("save", "", tr(key)));
    }
    if artist || crate::collection::can_pin(&id) {
        let on = crate::library::is_pinned(&crate::library::shelf(), &id);
        items.push(item("pin", SEP, tr(if on { "unpin" } else { "pin" })));
    }
    if !person && !s(&card, "artistId").is_empty() {
        items.push(item("artist", SEP, tr("ctxGoToArtist")));
    }
    let local = here && id.starts_with("lib:");
    if local {
        items.push(item("rename", SEP, tr("libRenameCollection")));
        items.push(item("delete", SEP, tr("libDeleteCollection")));
    }
    if list && !own {
        items.push(item("download", SEP, tr("ctxDownload")));
    }
    let url = link(&id);
    if url.is_some() {
        items.push(item("link", SEP, tr("ctxCopyLink")));
    }
    if list {
        items.push(item("copy-name", SEP, tr("ctxCopyName")));
    }
    // to, co ktoś sam zapisał, usuwa się z biblioteki, a nie ukrywa
    if !here && !own {
        items.push(if artist { item("block", SEP, tr("ctxBlockArtist")) } else { item("hide-all", SEP, tr("ctxHideEverywhere")) });
    }
    if items.is_empty() {
        return;
    }
    crate::menu::open(w, "track", anchor, items, move |w, key| match key {
        "play" | "shuffle" if artist => crate::play::artist(card.clone(), if key == "play" { "play" } else { "shuffle" }),
        "play" | "shuffle" => crate::play::collection(card.clone(), key == "shuffle"),
        "next" | "queue" => {
            let (title, next) = (s(&card, "title").to_string(), key == "next");
            page(&card, move |p| {
                crate::library::enqueue(p["items"].as_array().cloned().unwrap_or_default(), title, next)
            });
        }
        "add" => {
            let w = w.as_weak();
            page(&card, move |p| {
                let all = p["items"].as_array().cloned().unwrap_or_default();
                if let Some(w) = w.upgrade() {
                    crate::library::add_menu(&w, anchor, all, |_| ());
                }
            });
        }
        "download" => {
            let (w, id, title) = (w.as_weak(), id.clone(), s(&card, "title").to_string());
            page(&card, move |p| {
                let Some(w) = w.upgrade() else { return };
                let all = p["items"].as_array().cloned().unwrap_or_default();
                crate::spotify::settled(&w, all, move |_, t| {
                    toast::push(&tr("dlStarted").replace("{title}", &title), Tone::Info);
                    crate::downloads::all(id, t);
                });
            });
        }
        "copy-name" => {
            crate::settings::copy(&crate::trackmenu::name(&card), "nameCopied");
        }
        "hide-all" => crate::trackmenu::hide(std::slice::from_ref(&card), None),
        "block" => crate::blocklist::block_of(&json!({ "artist": card["title"], "artistId": id })),
        "radio" if artist => crate::play::artist(card.clone(), "radio"),
        "radio" => {
            let (title, cover) = (card["title"].clone(), card["cover"].clone());
            with_list_id(&card, move |id| {
                let radio = json!({ "id": format!("RDAMPL{id}"), "type": "playlist", "title": title, "artist": "", "cover": cover });
                crate::play::collection(radio, false);
            });
        }
        "save" if saved.is_some() => save(saved.clone().unwrap_or_default(), false, card.clone()),
        "save" if gone && artist => save(id.clone(), false, card.clone()),
        "save" if gone => {
            let item = card.clone();
            with_list_id(&card, move |id| save(id, false, item));
        }
        "save" if artist => save(id.clone(), true, card.clone()),
        "save" => {
            let item = card.clone();
            with_list_id(&card, move |id| save(id, true, item));
        }
        "pin" => crate::library::pin_and_tell(&card),
        "rename" | "delete" => crate::library::edit_collection(w, &id, key == "delete"),
        "artist" => crate::trackmenu::pick_artist(w, &card, Some(anchor)),
        "link" => crate::collection::copy_link(url.as_deref().unwrap_or("")),
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_links_to_its_own_page() {
        let to = |id| link(id).map(|l| l.replace("https://music.youtube.com/", ""));
        assert_eq!(to("UCabc").as_deref(), Some("channel/UCabc"));
        assert_eq!(to("MPREb_x").as_deref(), Some("browse/MPREb_x"));
        assert_eq!(to("VLPLx").as_deref(), Some("playlist?list=PLx"));
        assert_eq!(to("MPSPPLx").as_deref(), Some("playlist?list=PLx"));
        assert_eq!(to("VLRDCLAK5uy_x").as_deref(), Some("playlist?list=RDCLAK5uy_x"));
        assert_eq!(to("spotify:album:x"), None);
        assert_eq!(list_id("VLPLx"), Some("PLx"));
        assert_eq!(list_id("MPREb_x"), None);
        assert_eq!(list_id("MPSPPLx"), None);
    }
}
