// Menu utworu pod prawym przyciskiem: wiersze, karty, kolejka, „Dalej”, „Podobne” i okładka Co gra.
use crate::collection::Spot;
use crate::menu::SEP;
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Coll, Lib, MenuItem, Nav, Queue, Results, TrackCtx};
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

/// Utwór, a nie wykonawca, album czy lista: tylko on ma menu utworu.
pub fn is_track(t: &Value) -> bool {
    t["type"] == "track" || crate::playerview::video_id(t["id"].as_str().unwrap_or(""))
}

/// Link do utworu, z `&t=` od pełnej sekundy; id z YouTube nie ma znaków do kodowania.
pub(crate) fn link(id: &str, at: Option<f64>) -> String {
    let url = format!("https://music.youtube.com/watch?v={id}");
    match at.map(f64::floor).filter(|t| *t > 0.0) {
        Some(t) => format!("{url}&t={t}"),
        None => url,
    }
}

/// „Wykonawca - Tytuł”, a bez wykonawcy sam tytuł.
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

/// Pierwszy wykonawca bez dopisków po „ • ” i bez gości po przecinku albo „&”.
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
        if let Some(all) = crate::pickmenu::at(&src, i) {
            return crate::pickmenu::open(&w, &src, all, [x, y, 0.0, 0.0]);
        }
        let found = at(&src, i, j);
        let (track, card) = found.map_or((None, None), |t| if is_track(&t) { (Some(t), None) } else { (None, Some(t)) });
        if crate::preview::probing() {
            return track.into_iter().for_each(crate::preview::found);
        }
        if let Some(c) = card {
            return crate::cardmenu::open(&w, &src, c, [x, y, 0.0, 0.0]);
        }
        if let Some(t) = track {
            // menu działa na utworze z YouTube Music, więc ten ze Spotify najpierw dostaje odpowiednik
            crate::spotify::settled(&w, vec![t], move |w, mut found| {
                open(w, found.remove(0), src.as_str(), i, [x, y, 0.0, 0.0]);
            });
        }
    });
    let weak = w.as_weak();
    w.global::<TrackCtx>().on_go(move |src, i, what| {
        let (Some(w), Some(t)) = (weak.upgrade(), at(&src, i.max(0) as usize, 0)) else { return };
        match what.as_str() {
            "album" => go_album(&t),
            "like" => crate::favorites::toggle_of(Some(&t)),
            _ => pick_artist(&w, &t, None),
        }
    });
}

/// Pozycja listy `src`, której dotyczy menu albo klik.
fn at(src: &str, i: usize, j: usize) -> Option<Value> {
    let track = match src {
        "results" => crate::results::track_at(i),
        "top" => crate::results::top(),
        "home-hero" => crate::home::hero(),
        "explore-hero" => crate::explore::hero(),
        "home" => crate::home::track_at(i, j),
        "explore" => crate::explore::track_at(i, j),
        "browse" => crate::browse::track_at(i, j),
        "browse-top" => crate::browse::top_at(i),
        "collection" => crate::collection::track_at(i),
        "suggested" => crate::collection::suggested_at(i),
        "after" => crate::after::at(i, j),
        "library" => crate::library::item_at(i),
        "queue" => headless::with_queue(|q, _| q.get(i).cloned()),
        "up" => crate::playerview::up_at(i),
        "related" => crate::playerview::related_at(i),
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
    let yt = crate::playerview::video_id(&id);
    let episode = crate::episode::is_episode(&t);
    let uploaded = !t["upload"].is_null();
    let current = id == s(&headless::current_track(), "id");
    let at = (src == "now").then(|| headless::shown_position(&headless::shown_snapshot()));
    let list = match src {
        "collection" => crate::collection::list_ref(),
        "library" => crate::library::list_ref(),
        _ => None,
    };
    let selectable = matches!(src, "queue" | "library" | "collection" | "results");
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
        "queue" => Some(tr("removeFromQueue")),
        "collection" => crate::collection::remove_label(),
        "library" => crate::library::remove_label(),
        "now" => played_list(&t).map(|_| tr("pmRemove")),
        _ => None,
    };
    if let Some(label) = removal {
        items.push(item("remove-here", "", label));
    }
    let size = match src {
        "collection" => crate::collection::movable(),
        "library" => crate::library::movable(),
        _ => None,
    };
    // miejsca od razu jako id: lista pod otwartym menu może się w tym czasie wczytać od nowa
    let copy = if src == "collection" { crate::collection::copy_at } else { |_| 0 };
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
        // plik z dysku ma jedną ścieżkę, a telewizor dostaje własny adres
        if !dub_items(&id).is_empty() && !zp::is_downloaded(&id) && zp::cast_live().is_none() {
            items.push(item("dub", SEP, tr("ctxDub")));
        }
    }
    // wgranego pliku nie otworzy nikt poza właścicielem konta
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
    } else if crate::playerview::can_download(&id) {
        items.push(item("download", SEP, tr("ctxDownload")));
    }
    if yt && !episode && !uploaded {
        items.push(item("credits", SEP, tr("ctxCredits")));
    }
    if any {
        items.push(item("tags", SEP, tr("ctxTags")));
    }
    // utwór z płyty z CUE nie ma własnych tagów, a zmiana poszłaby w plik całej płyty
    let cut = || zp::pcm_file::of(&id).is_some_and(|p| zp::cue::split(&p).is_some());
    if crate::playerview::local_id(&id) && !cut() {
        items.push(item("file-tags", SEP, tr("fileTags")));
    }
    // stacja radiowa nie jest nagraniem, a w miejscu wykonawcy ma opis albo lecący utwór
    if zp::live::is_id(&id) {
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
    // dodanie do listy zostawia menu otwarte, z ptaszkiem przy niej
    let keys: Vec<String> = names.iter().map(|n| n.0.clone()).collect();
    let pick = move |k: &str| k.starts_with("collection:") && k != "collection:new" || keys.iter().any(|x| x == k);
    crate::menu::open_keeping(w, "track", anchor, items, pick, move |w, key| {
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
            "like" => crate::favorites::toggle_of(Some(&t)),
            "dislike" => crate::favorites::toggle_dislike_of(Some(&t)),
            "history" => crate::library::remove_history(vec![t.clone()]),
            "upload-delete" => crate::library::ask_uploads(w, vec![t.clone()]),
            "remove-here" if from_queue => w.global::<Queue>().invoke_remove(i as i32),
            "remove-here" if from_coll => crate::collection::remove_tracks(vec![t.clone()]),
            "remove-here" if from_now => {
                if let Some((list, title)) = played_list(&t) {
                    crate::collection::remove_from(list, title, vec![t.clone()]);
                }
            }
            "remove-here" => crate::library::remove_tracks(w, vec![t.clone()]),
            "move" => move_menu(w, anchor, (id.clone(), copy(i)), spots.clone(), !from_coll),
            "hide-here" => hide(std::slice::from_ref(&t), list.clone()),
            "hide-all" => hide(std::slice::from_ref(&t), None),
            "block" => crate::blocklist::block_of(&t),
            "artist" => pick_artist(w, &t, Some(anchor)),
            "album" => go_album(&t),
            "nerd" => crate::nerd::toggle(w),
            "dub" => second_menu(w, "dub", anchor, dub_items(&id), |_, dub| headless::switch_dub(dub)),
            "link" => crate::collection::copy_link(&link(&id, None)),
            "link-at" => crate::collection::copy_link(&link(&id, at)),
            "copy-name" => {
                crate::settings::copy(&name(&t), "nameCopied");
            }
            "download" => crate::downloads::add(&t),
            "export" => crate::downloads::export(vec![id.clone()]),
            "share" => crate::form::share(w, ""),
            "tweak" => crate::form::tweak(w, &t),
            "scrobble" => crate::form::scrobble(w, &t),
            "credits" => crate::form::credits(w, &t),
            "on-air" => {
                if let Some(song) = on_air(&t) {
                    crate::suggest::submit(w, &song);
                }
            }
            "tags" => crate::form::tags(w, std::slice::from_ref(&t)),
            "file-tags" => crate::form::file_tags(w, &t),
            "pm" => crate::playlists::open(),
            // ptaszek od razu, a nie po udanym zapisie; błąd i tak pokazuje toast
            _ if key != "collection:new" && !crate::menu::mark(w, key) => {}
            _ => {
                let name = names.iter().find(|n| n.0 == key).map(|n| n.1.clone()).unwrap_or_default();
                crate::library::add_chosen(w, key, &name, vec![t.clone()]);
            }
        }
    });
}

/// Własna playlista, z której gra utwór; dołożony ręcznie albo przez radio do niej nie należy.
fn played_list(t: &Value) -> Option<(String, String)> {
    if ["added", "similar", "suggested"].iter().any(|k| t[*k] == true) {
        return None;
    }
    let text = |k: &str| headless::plan_value(k).as_str().map(str::to_string);
    let id = text("playingFromId").filter(|id| crate::playlists::own_list(id))?;
    Some((id, text("playingFrom").unwrap_or_default()))
}

/// Dokąd menu może przesunąć wiersz `i` z `n`: klucz napisu i wiersz, przed którym stanie (`n` to koniec listy).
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
            false => crate::collection::move_to(id, before),
        }
    });
}

/// Druga lista w miejscu menu; w tej samej turze co zamknięcie pierwszej nie dostałaby fokusu klawiatury.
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
            crate::menu::open(&w, name, anchor, items, chosen);
        }
    });
}

/// Języki dźwięku filmu z dubbingiem, oryginał pierwszy; przy zwykłym utworze pusto.
fn dub_items(id: &str) -> Vec<MenuItem> {
    let (mut dubs, chosen) = zp::dubs::of(id);
    dubs.sort_by_key(|d| !d.original);
    let one = |d: zp::dubs::Dub| {
        let code = d.id.split(['-', '.']).next().unwrap_or("");
        let known = zp::i18n::languages().find(|l| l.0 == code).map(|l| l.1.to_string());
        let name = known.unwrap_or(d.name);
        let label = if d.original { tr("dubOriginal").replace("{name}", &name) } else { name };
        let mark = chosen.as_ref().map_or(d.original, |c| *c == d.id);
        MenuItem { mark, ..item(&d.id, "", label) }
    };
    dubs.into_iter().map(one).collect()
}

/// Utwór lecący w granej stacji; opis stacji nie ma „wykonawca - tytuł”.
fn on_air(t: &Value) -> Option<String> {
    let now = headless::with_queue(|q, i| q.get(i).cloned())?;
    let song = s(&now, "artist");
    (s(&now, "id") == s(t, "id") && song.contains(" - ")).then_some(song)
}

/// Pusta kolejka nie ma „po bieżącym”, więc utwór po prostu zaczyna grać, bez komunikatu.
pub(crate) fn enqueue(t: &Value, next: bool) {
    if let Some(sent) = zp::together::propose(t) {
        let (key, tone) = if sent { ("togetherSent", Tone::Success) } else { ("togetherClosed", Tone::Info) };
        toast::push_for(&tr(key).replace("{title}", &s(t, "title")), tone, 2200);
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

/// Z kontem lista „Zapisz na później” (SE), bez konta kolekcja o tej nazwie.
fn later(w: &AppWindow, t: &Value) {
    let t = t.clone();
    crate::episode::remember(&t, crate::episode::start(&s(&t, "id")), 0.0);
    if !w.global::<Nav>().get_authed() {
        let name = tr("episodesLater");
        // „Zapisz na później” nie staje się ostatnim celem „Dodaj do”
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

/// Radio od tego utworu gra od razu, a lista radia staje się kolejką.
fn radio(t: &Value) {
    let id = s(t, "id");
    let seq = crate::play::claim();
    let task = zp::rt::spawn(innertube::radio_native(id.clone(), true, None));
    let _ = slint::spawn_local(async move {
        let list: Vec<Value> = match task.await {
            Ok(Ok(v)) => v.as_array().cloned().unwrap_or_default(),
            _ => Vec::new(),
        };
        if crate::play::current() != seq {
            return;
        }
        match list.iter().find(|x| x["id"] == id.as_str()).or(list.first()).cloned() {
            Some(seed) => {
                crate::play::tracks(&seed, &list, None);
                crate::radio::load(&s(&seed, "id"), None);
            }
            None => toast::push(&tr("radioFailed"), Tone::Error),
        }
    });
}

/// Radio zastępuje resztę kolejki, utwór gra dalej.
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

/// Ukryte wszędzie albo tylko w liście `list` (id bez VL i tytuł).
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
        _ => tr("tracksHidden").replace("{count}", &crate::queue::tracks_label(tracks.len())),
    };
    toast::push_action(&text, Tone::Success, 6000, &tr("undo"), move |_| {
        // utwory ukryte w międzyczasie zostają ukryte
        let mut all = read().unwrap_or_default();
        all.retain(|h| !ours(h));
        all.extend(known.iter().cloned());
        prefs::put(filters::HIDDEN_KEY, &serde_json::to_string(&all).unwrap_or_default());
        crate::filters_changed();
    });
}

/// Strona wykonawcy, a przy kilku najpierw ich lista; bez `anchor` staje przy wskaźniku.
pub fn pick_artist(w: &AppWindow, t: &Value, anchor: Option<[f32; 4]>) {
    let all = t["artists"].as_array().cloned().unwrap_or_default();
    if all.len() < 2 {
        return go_artist(t);
    }
    let anchor = anchor.unwrap_or_else(|| {
        let ((x, y), k) = (crate::menu::cursor(), f64::from(w.window().scale_factor()));
        [(x / k) as f32, (y / k) as f32, 0.0, 0.0]
    });
    let items = all.iter().map(|a| item(&s(a, "id"), "", s(a, "name"))).collect();
    second_menu(w, "artists", anchor, items, move |_, id| {
        if let Some(a) = all.iter().find(|a| a["id"] == id) {
            go_artist(&json!({ "artist": a["name"], "artistId": id }));
        }
    });
}

/// odcinek prowadzi do audycji, utwór do strony pierwszego wykonawcy.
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
    let query = name.clone();
    let open = move |aid: String| {
        let page = json!({ "id": aid, "type": "artist", "title": name, "artist": "", "cover": "" });
        crate::play::item(&page, &[], "", false);
    };
    let known = s(t, "artistId");
    if !known.is_empty() {
        return open(known);
    }
    let id = s(t, "id");
    let _ = slint::spawn_local(async move {
        let refs = match crate::playerview::video_id(&id) {
            true => zp::rt::spawn(innertube::track_refs_native(id)).await.ok().and_then(Result::ok).unwrap_or_default(),
            false => Value::Null,
        };
        // pliku z dysku YouTube nie zna, a niektórych filmów nie wiąże z wykonawcą
        match refs["artistId"].as_str().filter(|a| !a.is_empty()) {
            Some(aid) => open(aid.to_string()),
            None if !query.is_empty() => crate::play::open_page(format!("search:{query}"), None),
            None => {}
        }
    });
}

/// Wiersze z list i półek często nie niosą albumu, podaje go dopiero odpowiedź next.
fn go_album(t: &Value) {
    let base = json!({
        "type": "album",
        // wykonawca utworu bywa gościem albo jednym z wielu na składance, więc album podpisze jego strona
        "artist": "",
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
        // lista, której nie da się układać, podaje zero wierszy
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
