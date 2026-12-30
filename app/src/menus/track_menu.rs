use crate::menus::popup_menu::SEP;
use crate::notifications::toast::{self, Tone};
use crate::ui::{AppWindow, Coll, Lib, MenuItem, Nav, Queue, Results, TrackCtx};
use crate::views::collection::Spot;
use serde_json::{json, Value};
use slint::{ComponentHandle, SharedString};
use zenith_player_lib::native_audio::headless;
use zenith_player_lib::{self as zp, filters, innertube, prefs};

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

pub fn is_track(t: &Value) -> bool {
    t["type"] == "track" || crate::player::now_playing::video_id(t["id"].as_str().unwrap_or(""))
}

pub(crate) fn link(id: &str, at: Option<f64>) -> String {
    let url = format!("https://music.youtube.com/watch?v={id}");
    match at.map(f64::floor).filter(|t| *t > 0.0) {
        Some(t) => format!("{url}&t={t}"),
        None => url,
    }
}

pub(crate) fn name(t: &Value) -> String {
    let (artist, title) = (s(t, "artist"), s(t, "title"));
    if artist.is_empty() { title } else { format!("{artist} - {title}") }
}

pub(crate) fn clock(sec: f64) -> String {
    let t = sec.max(0.0) as u64;
    match t / 3600 {
        0 => format!("{}:{:02}", t / 60, t % 60),
        h => format!("{h}:{:02}:{:02}", t / 60 % 60, t % 60),
    }
}

pub fn first_artist(t: &Value) -> String {
    let a = s(t, "artist");
    let main = a.split(" • ").next().unwrap_or("");
    main.split([',']).next().unwrap_or("").split(" & ").next().unwrap_or("").trim().to_string()
}

pub fn install(w: &AppWindow) {
    let weak = w.as_weak();
    w.global::<TrackCtx>().on_open(move |src, i, j, x, y| {
        let Some(w) = weak.upgrade() else { return };
        let (i, j) = (i.max(0) as usize, j.max(0) as usize);
        if let Some(all) = crate::menus::selection_menu::at(&src, i) {
            return crate::menus::selection_menu::open(&w, &src, all, [x, y, 0.0, 0.0]);
        }
        let found = at(&src, i, j);
        let (track, card) = found.map_or((None, None), |t| if is_track(&t) { (Some(t), None) } else { (None, Some(t)) });
        if crate::player::chorus_preview::probing() {
            return track.into_iter().for_each(crate::player::chorus_preview::found);
        }
        if let Some(c) = card {
            return crate::menus::card_menu::open(&w, &src, c, [x, y, 0.0, 0.0]);
        }
        if let Some(t) = track {
            crate::integrations::spotify::settled(&w, vec![t], move |w, mut found| {
                open(w, found.remove(0), src.as_str(), i, [x, y, 0.0, 0.0]);
            });
        }
    });
    let weak = w.as_weak();
    w.global::<TrackCtx>().on_go(move |src, i, what| {
        let (Some(w), Some(t)) = (weak.upgrade(), at(&src, i.max(0) as usize, 0)) else { return };
        match what.as_str() {
            "album" => go_album(&t),
            "like" => crate::library::favorites::toggle_of(Some(&t)),
            _ => pick_artist(&w, &t, None),
        }
    });
}

fn at(src: &str, i: usize, j: usize) -> Option<Value> {
    let track = match src {
        "results" => crate::views::search_results::track_at(i),
        "top" => crate::views::search_results::top(),
        "home-hero" => crate::views::home::hero(),
        "explore-hero" => crate::views::explore::hero(),
        "home" => crate::views::home::track_at(i, j),
        "explore" => crate::views::explore::track_at(i, j),
        "browse" => crate::views::browse::track_at(i, j),
        "browse-top" => crate::views::browse::top_at(i),
        "collection" => crate::views::collection::track_at(i),
        "suggested" => crate::views::collection::suggested_at(i),
        "after" => crate::views::collection_shelves::at(i, j),
        "library" => crate::library::item_at(i),
        "queue" => headless::with_queue(|q, _| q.get(i).cloned()),
        "up" => crate::player::now_playing::up_at(i),
        "related" => crate::player::now_playing::related_at(i),
        "now" => Some(headless::current_track()),
        _ => None,
    };
    track.filter(|t| !s(t, "id").is_empty())
}

pub(crate) fn item(key: &str, section: &str, label: String) -> MenuItem {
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
    let yt = crate::player::now_playing::video_id(&id);
    let episode = crate::player::episode::is_episode(&t);
    let uploaded = !t["upload"].is_null();
    let current = id == s(&headless::current_track(), "id");
    let at = (src == "now").then(|| headless::shown_position(&headless::shown_snapshot()));
    let list = match src {
        "collection" => crate::views::collection::list_ref(),
        "library" => crate::library::list_ref(),
        _ => None,
    };
    let selectable = matches!(src, "queue" | "library" | "collection" | "results");
    let downloads = src == "library" && crate::library::on_downloads();
    let (liked, disliked) = crate::library::favorites::rating(&id);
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
        "queue" => Some(tr("removeFromQueue")),
        "collection" => crate::views::collection::remove_label(),
        "library" => crate::library::remove_label(),
        "now" => played_list(&t).map(|_| tr("pmRemove")),
        _ => None,
    };
    if let Some(label) = removal {
        items.push(item("remove-here", "", label));
    }
    let size = match src {
        "collection" => crate::views::collection::movable(),
        "library" => crate::library::movable(),
        _ => None,
    };
    let copy = if src == "collection" { crate::views::collection::copy_at } else { |_| 0 };
    let spots: Vec<(&str, Option<Spot>)> = places(size.unwrap_or(0), i)
        .into_iter()
        .map(|(k, j)| (k, self::at(src, j, 0).map(|t| (s(&t, "id"), copy(j)))))
        .collect();
    if !spots.is_empty() {
        items.push(item("move", "", tr("moveSong")));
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
        if !dub_items(&id).is_empty() && !zp::is_downloaded(&id) && zp::cast_live().is_none() {
            items.push(item("dub", SEP, tr("ctxDub")));
        }
    }
    if yt && !uploaded {
        items.push(item("link", SEP, tr("ctxCopyLink")));
        if let Some(sec) = at {
            items.push(item("link-at", SEP, tr("ctxCopyLinkAt").replace("{time}", &clock(sec))));
        }
    }
    items.push(item("copy-name", SEP, tr("ctxCopyName")));
    if current {
        items.push(item("share", SEP, tr("shareCard")));
    }
    let any = crate::player::now_playing::track_id(&id);
    if any {
        items.push(item("tweak", SEP, tr("tweakTitle")));
    }
    let scrobbles = crate::settings::plugin_on("lastfm-scrobbler") || crate::settings::plugin_on("listenbrainz-scrobbler");
    if any && scrobbles {
        items.push(item("scrobble", SEP, tr("scrobbleFix")));
    }
    if downloads {
        items.push(item("export", SEP, tr("dlExportOne")));
    } else if crate::player::now_playing::can_download(&id) {
        items.push(item("download", SEP, tr("ctxDownload")));
    }
    if yt && !episode && !uploaded {
        items.push(item("credits", SEP, tr("ctxCredits")));
    }
    if any {
        items.push(item("tags", SEP, tr("ctxTags")));
    }
    let cut = || zp::pcm_file::of(&id).is_some_and(|p| zp::cue::split(&p).is_some());
    if crate::player::now_playing::local_id(&id) && !cut() {
        items.push(item("file-tags", SEP, tr("fileTags")));
    }
    if zp::live_radio::is_id(&id) {
        items.retain(|m| matches!(m.key.as_str(), "select" | "next" | "queue" | "like" | "remove-here"));
        if on_air(&t).is_some() {
            items.push(item("on-air", SEP, tr("ctxFindOnAir")));
        }
    }
    let adds = crate::library::add_items(std::slice::from_ref(&t));
    let names: Vec<(String, String)> = adds
        .iter()
        .filter(|m| !m.key.is_empty() && !m.key.starts_with("collection:"))
        .map(|m| (m.key.to_string(), m.label.to_string()))
        .collect();
    items.extend(adds);
    if w.global::<Nav>().get_authed() {
        items.push(item("pm", &zp::i18n::upper(&tr("ctxAddToPlaylist")), tr("pmOpen")));
    }
    let from_queue = src == "queue";
    let from_coll = src == "collection";
    let from_now = src == "now";
    let from_results = src == "results";
    let keys: Vec<String> = names.iter().map(|n| n.0.clone()).collect();
    let pick = move |k: &str| k.starts_with("collection:") && k != "collection:new" || keys.iter().any(|x| x == k);
    crate::menus::popup_menu::open_keeping(w, "track", anchor, items, pick, move |w, key| {
        match key {
            "" => {}
            "select" if from_queue => w.global::<Queue>().invoke_select(i as i32, true, false),
            "select" if from_coll => w.global::<Coll>().invoke_select(i as i32, true, false),
            "select" if from_results => w.global::<Results>().invoke_select(i as i32, true, false),
            "select" => w.global::<Lib>().invoke_select(i as i32, true, false),
            "next" | "queue" => enqueue(&t, key == "next"),
            "later" => later(w, &t),
            "radio" if id == s(&headless::current_track(), "id") => radio_here(&t),
            "radio" => radio(&t),
            "like" => crate::library::favorites::toggle_of(Some(&t)),
            "dislike" => crate::library::favorites::toggle_dislike_of(Some(&t)),
            "history" => crate::library::remove_history(vec![t.clone()]),
            "upload-delete" => crate::library::ask_uploads(w, vec![t.clone()]),
            "remove-here" if from_queue => w.global::<Queue>().invoke_remove(i as i32),
            "remove-here" if from_coll => crate::views::collection::remove_tracks(vec![t.clone()]),
            "remove-here" if from_now => {
                if let Some((list, title)) = played_list(&t) {
                    crate::views::collection::remove_from(list, title, vec![t.clone()]);
                }
            }
            "remove-here" => crate::library::remove_tracks(w, vec![t.clone()]),
            "move" => move_menu(w, anchor, (id.clone(), copy(i)), spots.clone(), !from_coll),
            "hide-here" => hide(std::slice::from_ref(&t), list.clone()),
            "hide-all" => hide(std::slice::from_ref(&t), None),
            "block" => crate::settings::blocked_artists::block_of(&t),
            "artist" => pick_artist(w, &t, Some(anchor)),
            "album" => go_album(&t),
            "nerd" => crate::player::playback_stats::toggle(w),
            "dub" => second_menu(w, "dub", anchor, dub_items(&id), |_, dub| headless::switch_dub(dub)),
            "link" => crate::views::collection::copy_link(&link(&id, None)),
            "link-at" => crate::views::collection::copy_link(&link(&id, at)),
            "copy-name" => {
                crate::settings::copy(&name(&t), "nameCopied");
            }
            "download" => crate::library::downloads::add(&t),
            "export" => crate::library::downloads::export(vec![id.clone()]),
            "share" => crate::dialogs::form_dialog::share(w, ""),
            "tweak" => crate::dialogs::form_dialog::tweak(w, &t),
            "scrobble" => crate::dialogs::form_dialog::scrobble(w, &t),
            "credits" => crate::dialogs::form_dialog::credits(w, &t),
            "on-air" => {
                if let Some(song) = on_air(&t) {
                    crate::views::search_suggestions::submit(w, &song);
                }
            }
            "tags" => crate::dialogs::form_dialog::tags(w, std::slice::from_ref(&t)),
            "file-tags" => crate::dialogs::form_dialog::file_tags(w, &t),
            "pm" => crate::library::playlist_manager::open(),
            _ if key != "collection:new" && !crate::menus::popup_menu::mark(w, key) => {}
            _ => {
                let name = names.iter().find(|n| n.0 == key).map(|n| n.1.clone()).unwrap_or_default();
                crate::library::add_chosen(w, key, &name, vec![t.clone()]);
            }
        }
    });
}

fn played_list(t: &Value) -> Option<(String, String)> {
    if ["added", "similar", "suggested"].iter().any(|k| t[*k] == true) {
        return None;
    }
    let text = |k: &str| headless::plan_value(k).as_str().map(str::to_string);
    let id = text("playingFromId").filter(|id| crate::library::playlist_manager::own_list(id))?;
    Some((id, text("playingFrom").unwrap_or_default()))
}

fn places(n: usize, i: usize) -> Vec<(&'static str, usize)> {
    let all = [
        ("moveTop", 0, i > 1),
        ("moveUp", i.saturating_sub(1), i > 0),
        ("moveDown", i + 2, i + 1 < n),
        ("moveBottom", n, i + 2 < n),
    ];
    all.into_iter().filter(|p| i < n && p.2).map(|p| (p.0, p.1)).collect()
}

fn move_menu(w: &AppWindow, anchor: [f32; 4], id: Spot, spots: Vec<(&'static str, Option<Spot>)>, own: bool) {
    let items = spots.iter().map(|(k, _)| item(k, "", tr(k))).collect();
    second_menu(w, "move", anchor, items, move |_, key| {
        let Some((_, before)) = spots.iter().find(|p| p.0 == key) else { return };
        let (id, before) = (id.clone(), before.clone());
        match own {
            true => crate::library::move_to(id.0, before.map(|b| b.0)),
            false => crate::views::collection::move_to(id, before),
        }
    });
}

fn second_menu(
    w: &AppWindow,
    name: &'static str,
    anchor: [f32; 4],
    items: Vec<MenuItem>,
    chosen: impl Fn(&AppWindow, &str) + 'static,
) {
    let w = w.as_weak();
    slint::Timer::single_shot(std::time::Duration::ZERO, move || {
        if let Some(w) = w.upgrade() {
            crate::menus::popup_menu::open(&w, name, anchor, items, chosen);
        }
    });
}

fn dub_items(id: &str) -> Vec<MenuItem> {
    let (mut dubs, chosen) = zp::dubbing::of(id);
    dubs.sort_by_key(|d| !d.original);
    let one = |d: zp::dubbing::Dub| {
        let code = d.id.split(['-', '.']).next().unwrap_or("");
        let known = zp::i18n::languages().find(|l| l.0 == code).map(|l| l.1.to_string());
        let name = known.unwrap_or(d.name);
        let label = if d.original { tr("dubOriginal").replace("{name}", &name) } else { name };
        let mark = chosen.as_ref().map_or(d.original, |c| *c == d.id);
        MenuItem { mark, ..item(&d.id, "", label) }
    };
    dubs.into_iter().map(one).collect()
}

fn on_air(t: &Value) -> Option<String> {
    let now = headless::with_queue(|q, i| q.get(i).cloned())?;
    let song = s(&now, "artist");
    (s(&now, "id") == s(t, "id") && song.contains(" - ")).then_some(song)
}

pub(crate) fn enqueue(t: &Value, next: bool) {
    if let Some(sent) = zp::together::propose(t) {
        let (key, tone) = if sent { ("togetherSent", Tone::Success) } else { ("togetherClosed", Tone::Info) };
        toast::push_for(&tr(key).replace("{title}", &s(t, "title")), tone, 2200);
        return;
    }
    let empty = headless::with_queue(|q, _| q.is_empty());
    headless::insert_track(t, next);
    crate::player::player_bar::poke();
    if !empty {
        let key = if next { "ctxQueuedNext" } else { "ctxQueued" };
        toast::push_for(&tr(key).replace("{title}", &s(t, "title")), Tone::Success, 2200);
    }
}

fn later(w: &AppWindow, t: &Value) {
    let t = t.clone();
    crate::player::episode::remember(&t, crate::player::episode::start(&s(&t, "id")), 0.0);
    if !w.global::<Nav>().get_authed() {
        let name = tr("episodesLater");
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

fn radio(t: &Value) {
    let id = s(t, "id");
    let seq = crate::player::play_actions::claim();
    let task = zp::rt::spawn(innertube::radio_native(id.clone(), true, None));
    let _ = slint::spawn_local(async move {
        let list: Vec<Value> = match task.await {
            Ok(Ok(v)) => v.as_array().cloned().unwrap_or_default(),
            _ => Vec::new(),
        };
        if crate::player::play_actions::current() != seq {
            return;
        }
        match list.iter().find(|x| x["id"] == id.as_str()).or(list.first()).cloned() {
            Some(seed) => {
                crate::player::play_actions::tracks(&seed, &list, None);
                crate::player::radio_tuning::load(&s(&seed, "id"), None);
            }
            None => toast::push(&tr("radioFailed"), Tone::Error),
        }
    });
}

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
        if s(&headless::current_track(), "id") != id {
            return;
        }
        crate::player::queue::radio_here(list);
        crate::player::radio_tuning::reset();
        crate::player::radio_tuning::load(&id, None);
        toast::push(&tr("radioStarted").replace("{title}", &title), Tone::Success);
    });
}

pub(crate) fn hide(tracks: &[Value], list: Option<(String, String)>) {
    let read = || prefs::value(filters::HIDDEN_KEY).and_then(|v| serde_json::from_str::<Vec<Value>>(&v).ok());
    let mut all = read().unwrap_or_default();
    let place = list.as_ref().map_or(Value::Null, |l| l.0.as_str().into());
    let ids: std::collections::HashSet<String> = tracks.iter().map(|t| s(t, "id")).collect();
    let ours = move |h: &Value| h["in"] == place && ids.contains(h["id"].as_str().unwrap_or(""));
    let known: Vec<Value> = all.iter().filter(|h| ours(h)).cloned().collect();
    all.retain(|h| !ours(h));
    all.extend(tracks.iter().map(|t| {
        let mut e = json!({ "id": s(t, "id"), "title": s(t, "title"), "artist": s(t, "artist") });
        if let Some((id, title)) = &list {
            e["in"] = id.as_str().into();
            e["inTitle"] = title.as_str().into();
        }
        e
    }));
    prefs::put(filters::HIDDEN_KEY, &serde_json::to_string(&all).unwrap_or_default());
    crate::filters_changed();
    let text = match tracks {
        [t] => tr("trackHidden").replace("{title}", &s(t, "title")),
        _ => tr("tracksHidden").replace("{count}", &crate::player::queue::tracks_label(tracks.len())),
    };
    toast::push_action(&text, Tone::Success, 6000, &tr("undo"), move |_| {
        let mut all = read().unwrap_or_default();
        all.retain(|h| !ours(h));
        all.extend(known.iter().cloned());
        prefs::put(filters::HIDDEN_KEY, &serde_json::to_string(&all).unwrap_or_default());
        crate::filters_changed();
    });
}

pub fn pick_artist(w: &AppWindow, t: &Value, anchor: Option<[f32; 4]>) {
    let all = t["artists"].as_array().cloned().unwrap_or_default();
    if all.len() < 2 {
        return go_artist(t);
    }
    let anchor = anchor.unwrap_or_else(|| {
        let ((x, y), k) = (crate::menus::popup_menu::cursor(), f64::from(w.window().scale_factor()));
        [(x / k) as f32, (y / k) as f32, 0.0, 0.0]
    });
    let items = all.iter().map(|a| item(&s(a, "id"), "", s(a, "name"))).collect();
    second_menu(w, "artists", anchor, items, move |_, id| {
        if let Some(a) = all.iter().find(|a| a["id"] == id) {
            go_artist(&json!({ "artist": a["name"], "artistId": id }));
        }
    });
}

pub fn go_artist(t: &Value) {
    let show = s(t, "show");
    if !show.is_empty() {
        let page = json!({
            "id": show, "type": "podcast", "title": s(t, "artist"), "artist": "",
            "cover": t["cover"], "coverSmall": t["coverSmall"], "coverLarge": t["coverLarge"],
        });
        return crate::player::play_actions::item(&page, &[], "", false);
    }
    let name = first_artist(t);
    let query = name.clone();
    let open = move |aid: String| {
        let page = json!({ "id": aid, "type": "artist", "title": name, "artist": "", "cover": "" });
        crate::player::play_actions::item(&page, &[], "", false);
    };
    let known = s(t, "artistId");
    if !known.is_empty() {
        return open(known);
    }
    let id = s(t, "id");
    let _ = slint::spawn_local(async move {
        let refs = match crate::player::now_playing::video_id(&id) {
            true => zp::rt::spawn(innertube::track_refs_native(id)).await.ok().and_then(Result::ok).unwrap_or_default(),
            false => Value::Null,
        };
        match refs["artistId"].as_str().filter(|a| !a.is_empty()) {
            Some(aid) => open(aid.to_string()),
            None if !query.is_empty() => crate::player::play_actions::open_page(format!("search:{query}"), None),
            None => {}
        }
    });
}

fn go_album(t: &Value) {
    let base = json!({
        "type": "album",
        "artist": "",
        "cover": t["cover"], "coverSmall": t["coverSmall"], "coverLarge": t["coverLarge"],
    });
    let open = move |aid: String, title: String| {
        let mut page = base.clone();
        page["id"] = aid.into();
        page["title"] = title.into();
        crate::player::play_actions::item(&page, &[], "", false);
    };
    let known = s(t, "albumId");
    if !known.is_empty() {
        return open(known, s(t, "album"));
    }
    let task = zp::rt::spawn(innertube::track_refs_native(s(t, "id")));
    let _ = slint::spawn_local(async move {
        match task.await {
            Ok(Ok(r)) if r["albumId"].as_str().is_some_and(|a| !a.is_empty()) => open(s(&r, "albumId"), s(&r, "album")),
            Ok(Ok(_)) => toast::push(&tr("ctxAlbumNotFound"), Tone::Info),
            Ok(Err(e)) => toast::push(&toast::error_text(&e), Tone::Error),
            Err(_) => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_is_offered_only_places_other_than_its_own() {
        assert_eq!(places(4, 0), [("moveDown", 2), ("moveBottom", 4)]);
        assert_eq!(places(4, 2), [("moveTop", 0), ("moveUp", 1), ("moveDown", 4)]);
        assert_eq!(places(4, 3), [("moveTop", 0), ("moveUp", 2)]);
        assert!(places(1, 0).is_empty() && places(0, 3).is_empty());
    }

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
