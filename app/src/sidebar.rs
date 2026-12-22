// „Twoje playlisty” w pasku bocznym (SidebarPlaylists.tsx): przypięte, Ulubione, foldery, reszta i ukryte.
use crate::covers;
use crate::library::{self, is_hidden, is_pinned, shelf, shelf_save};
use crate::ui::{AppWindow, MenuItem, Nav, PlRow, Pls};
use serde_json::{json, Value};
use slint::{ComponentHandle, Image, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use zenith_player_lib::{self as zp, cover_cache};

#[derive(Default)]
struct St {
    // playlisty konta (getUserPlaylists); bez konta pusto
    user: Vec<Value>,
    show_hidden: bool,
    thumbs: HashMap<String, Image>,
    asked: Vec<String>,
}

thread_local! {
    // przycisk „…” ostatniego menu wiersza: tam otwiera się też wybór folderu
    static ANCHOR: std::cell::Cell<[f32; 4]> = const { std::cell::Cell::new([0.0; 4]) };
    static ST: RefCell<St> = RefCell::default();
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn text(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

fn bare(id: &str) -> &str {
    id.strip_prefix("VL").unwrap_or(id)
}

/// sidebarLists: playlisty konta bez „Polubionych” (to te same utwory co Ulubione) i kolekcje z tego komputera.
fn lists(user: &[Value], cols: &[Value]) -> Vec<Value> {
    user.iter()
        .filter(|p| !matches!(p["id"].as_str(), Some("VLLM" | "LM")))
        .cloned()
        .chain(cols.iter().map(|c| {
            json!({ "id": format!("lib:{}", c["id"]), "type": "playlist", "title": c["name"], "artist": "", "cover": "" })
        }))
        .collect()
}

/// arrangePlaylists: lista spoza własnej kolejności staje na górze.
fn arrange(sh: &Value, items: &[Value]) -> Vec<Value> {
    let Some(order) = sh["order"].as_array() else {
        return items.to_vec();
    };
    let at = |x: &Value| {
        let id = bare(x["id"].as_str().unwrap_or(""));
        order
            .iter()
            .position(|o| o.as_str() == Some(id))
            .map_or(-1, |i| i as i64)
    };
    let mut out = items.to_vec();
    out.sort_by_key(at);
    out
}

struct Groups {
    root: Vec<Value>,
    folders: Vec<(Value, Vec<Value>)>,
    hidden: Vec<Value>,
}

/// groupPlaylists: przypięte stoją osobno na górze, więc tu ich nie ma.
fn group(sh: &Value, items: &[Value]) -> Groups {
    let mut g = Groups {
        root: Vec::new(),
        folders: sh["folders"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| (f.clone(), Vec::new()))
            .collect(),
        hidden: Vec::new(),
    };
    for it in arrange(sh, items) {
        let id = text(&it, "id");
        if is_pinned(sh, &id) {
            continue;
        }
        if is_hidden(sh, &id) {
            g.hidden.push(it);
            continue;
        }
        let f = sh["assign"][&id].as_str().unwrap_or("");
        match g
            .folders
            .iter_mut()
            .find(|(x, _)| !f.is_empty() && x["id"] == f)
        {
            Some((_, list)) => list.push(it),
            None => g.root.push(it),
        }
    }
    g
}

/// movePlaylist: przestawia wiersz w widocznej liście, a kolejność zapisuje dla wszystkich.
fn move_playlist(sh: &Value, all: &[Value], shown: &[Value], from: usize, to: usize) -> Value {
    let (Some(moved), true) = (shown.get(from), to < shown.len() && from != to) else {
        return sh.clone();
    };
    let mut list = shown.to_vec();
    let m = list.remove(from);
    list.insert(to, m);
    let id = |x: &Value| bare(x["id"].as_str().unwrap_or("")).to_string();
    let moved = id(moved);
    let mut order: Vec<String> = arrange(sh, all)
        .iter()
        .map(id)
        .filter(|x| *x != moved)
        .collect();
    let at = match list.get(to + 1) {
        Some(next) => order.iter().position(|x| *x == id(next)),
        None => order
            .iter()
            .position(|x| *x == id(&list[to - 1]))
            .map(|i| i + 1),
    };
    order.insert(at.unwrap_or(order.len()).min(order.len()), moved);
    let mut next = sh.clone();
    next["order"] = json!(order);
    next
}

fn pin_kind(t: &Value) -> &'static str {
    let id = t["id"].as_str().unwrap_or("");
    if id.starts_with("lib:") {
        "archive"
    } else if t["type"] == "artist" {
        "artist"
    } else {
        "list"
    }
}

/// Wiersze paska od nowa: po zmianie kolekcji, przypięć, folderów albo playlist konta.
pub fn render(w: &AppWindow) {
    let sh = shelf();
    let (user, show_hidden) = ST.with(|s| {
        let s = s.borrow();
        (s.user.clone(), s.show_hidden)
    });
    let all = lists(&user, &library::collections());
    let pins: Vec<Value> = sh["pins"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            // nazwa i okładka przypiętej listy z konta mogły się zmienić od przypięcia
            all.iter()
                .find(|x| x["id"] == p["id"])
                .cloned()
                .unwrap_or_else(|| p.clone())
        })
        .collect();
    let g = group(&sh, &all);
    let mut rows: Vec<PlRow> = Vec::new();
    let (mut n, mut px) = (0i32, 0.0f32);
    let mut want = Vec::new();
    let mut item = |kind: &str, t: &Value, indent: bool, dim: bool, n: i32, px: f32| {
        let url = t["cover"].as_str().unwrap_or("").to_string();
        let cover = ST.with(|s| s.borrow().thumbs.get(&url).cloned());
        if !url.is_empty() && cover.is_none() {
            want.push(url);
        }
        PlRow {
            kind: kind.into(),
            id: text(t, "id").into(),
            title: text(t, "title").into(),
            icon: pin_kind(t).into(),
            has_cover: cover.is_some(),
            cover: cover.unwrap_or_default(),
            round: t["type"] == "artist",
            indent,
            dim,
            n,
            px,
        }
    };
    if !pins.is_empty() {
        for p in &pins {
            rows.push(item("pin", p, false, false, n, px));
            n += 1;
        }
        // .sidebar-pins: padding-bottom 8, linia 1 px, margin-bottom 8
        rows.push(PlRow {
            kind: "rule".into(),
            n,
            px: px + 8.0,
            ..PlRow::default()
        });
        px += 8.0 + 1.0 + 8.0 + 4.0;
    }
    rows.push(PlRow {
        kind: "fav".into(),
        title: tr("favs").into(),
        icon: "heart".into(),
        n,
        px,
        ..PlRow::default()
    });
    n += 1;
    px += 4.0;
    for (f, list) in &g.folders {
        let open = !f["collapsed"].as_bool().unwrap_or(false);
        rows.push(PlRow {
            kind: "folder".into(),
            id: text(f, "id").into(),
            title: text(f, "name").into(),
            icon: if open { "folder-open" } else { "folder" }.into(),
            n,
            px,
            ..PlRow::default()
        });
        n += 1;
        if open {
            for t in list {
                rows.push(item("list", t, true, false, n, px));
                n += 1;
            }
        }
        px += 4.0;
    }
    for t in &g.root {
        rows.push(item("list", t, false, false, n, px));
        n += 1;
    }
    if !g.hidden.is_empty() {
        px += 4.0;
        rows.push(PlRow {
            kind: "toggle".into(),
            title: tr("plHidden")
                .replace("{n}", &g.hidden.len().to_string())
                .into(),
            icon: "eye".into(),
            n,
            px,
            ..PlRow::default()
        });
        // przycisk bez ramki jest o 2 px niższy od wiersza z ramką
        n += 1;
        px += 4.0 - 2.0;
        if show_hidden {
            for t in &g.hidden {
                rows.push(item("list", t, false, true, n, px));
                n += 1;
            }
        }
    }
    let pls = w.global::<Pls>();
    let authed = zp::innertube::signed_in_native();
    pls.set_authed(authed);
    w.global::<Nav>().set_authed(authed);
    pls.set_rows(ModelRc::new(VecModel::from(rows)));
    pls.set_n(n);
    pls.set_px(px);
    let px = (18.0 * w.window().scale_factor()).round().max(1.0) as u32;
    for url in want {
        fetch(url, px);
    }
}

fn fetch(url: String, px: u32) {
    let fresh = ST.with(|s| {
        let mut s = s.borrow_mut();
        let fresh = !s.asked.contains(&url);
        if fresh {
            s.asked.push(url.clone());
        }
        fresh
    });
    if !fresh {
        return;
    }
    zp::rt::spawn(async move {
        let bytes = cover_cache::get(covers::cache_px(px), url.clone())
            .await
            .ok();
        let fitted = move || {
            let fit = bytes.and_then(|b| covers::fit(&b, px, px, 1.0));
            fit.unwrap_or_else(|| covers::stub(px, px))
        };
        let Ok(buf) = zp::rt::spawn_blocking(fitted).await else {
            return;
        };
        let _ = slint::invoke_from_event_loop(move || {
            ST.with(|s| {
                s.borrow_mut()
                    .thumbs
                    .insert(url.clone(), Image::from_rgb8(buf))
            });
            with_window(render);
        });
    });
}

/// Playlisty konta z ostatniego `load_user`; bez konta puste.
pub fn user_lists() -> Vec<Value> {
    ST.with(|s| s.borrow().user.clone())
}

/// getUserPlaylists: playlisty konta do paska; bez konta lista pusta.
pub fn load_user() {
    zp::rt::spawn(async {
        let got = zp::innertube::user_playlists_native()
            .await
            .unwrap_or_default();
        let _ = slint::invoke_from_event_loop(move || {
            let user = got.as_array().cloned().unwrap_or_default();
            ST.with(|s| s.borrow_mut().user = user);
            with_window(render);
        });
    });
}

/// Listy z paska (konto, kolekcje) dla palety.
pub fn all_lists() -> Vec<Value> {
    let user = ST.with(|s| s.borrow().user.clone());
    lists(&user, &library::collections())
}

fn find(id: &str) -> Option<Value> {
    let user = ST.with(|s| s.borrow().user.clone());
    let sh = shelf();
    lists(&user, &library::collections())
        .into_iter()
        .chain(sh["pins"].as_array().cloned().unwrap_or_default())
        .find(|x| x["id"] == id)
}

fn entry(key: &str, label: String) -> MenuItem {
    MenuItem {
        key: key.into(),
        section: SharedString::new(),
        label: label.into(),
        hint: SharedString::new(),
        mark: false,
        danger: key == "delete",
    }
}

/// Menu „…” wiersza: przypięcie, kolejność, folder, ukrycie, zmiana nazwy i usunięcie; folder: nazwa i usunięcie.
fn menu(w: &AppWindow, kind: &str, id: &str, anchor: [f32; 4]) {
    let sh = shelf();
    let mut items = Vec::new();
    if kind == "folder" {
        items.push(entry("rename-folder", tr("renameFolder")));
        items.push(entry("delete-folder", tr("deleteFolder")));
    } else {
        let pinned = is_pinned(&sh, id);
        items.push(entry("pin", tr(if pinned { "unpin" } else { "pin" })));
        let (shown, at) = shown_list(kind, id);
        if shown.len() > 1 {
            if at > 0 {
                items.push(entry("up", tr("moveUp")));
            }
            if at + 1 < shown.len() {
                items.push(entry("down", tr("moveDown")));
            }
        }
        if kind == "list" {
            items.push(entry("folder", tr("moveToFolder")));
            let hidden = is_hidden(&sh, id);
            items.push(entry("hide", tr(if hidden { "plShow" } else { "plHide" })));
            if id.starts_with("lib:") || crate::playlists::editable_id(id) {
                items.push(entry("rename", tr("renamePlaylist")));
                items.push(entry("delete", tr("deletePlaylist")));
            }
        }
    }
    let (kind, id) = (kind.to_string(), id.to_string());
    ANCHOR.set(anchor);
    crate::menu::open(w, "sidebar-pl", anchor, items, move |w, key| {
        act(w, &kind, &id, key)
    });
}

/// FolderDialog „Przenieś do folderu” jako drugie menu w tym samym miejscu: bez folderu, foldery, nowy folder.
// shortcut: wybór w menu zamiast okna z listą rozwijaną; okno, gdy Form dostanie pole wyboru
fn folder_menu(w: &AppWindow, id: &str) {
    let sh = shelf();
    let now = sh["assign"][id].as_str().unwrap_or("").to_string();
    let anchor = ANCHOR.get();
    let mut items = vec![MenuItem { mark: now.is_empty(), ..entry("folder:", tr("noFolder")) }];
    for f in sh["folders"].as_array().into_iter().flatten() {
        let fid = text(f, "id");
        items.push(MenuItem { mark: fid == now, ..entry(&format!("folder:{fid}"), text(f, "name")) });
    }
    items.push(entry("folder:new", tr("newFolder")));
    let (kind, id) = ("list".to_string(), id.to_string());
    crate::menu::open(w, "sidebar-pl", anchor, items, move |w, key| act(w, &kind, &id, key));
    crate::menu::header(w, "sidebar-pl", &tr("moveToFolder"), false);
}

/// Lista, w której stoi wiersz (przypięte, folder, reszta albo ukryte), i jego miejsce w niej.
fn shown_list(kind: &str, id: &str) -> (Vec<Value>, usize) {
    let sh = shelf();
    if kind == "pin" {
        let pins = sh["pins"].as_array().cloned().unwrap_or_default();
        let at = pins.iter().position(|p| p["id"] == id).unwrap_or(0);
        return (pins, at);
    }
    let user = ST.with(|s| s.borrow().user.clone());
    let g = group(&sh, &lists(&user, &library::collections()));
    let all = std::iter::once(g.root)
        .chain(g.folders.into_iter().map(|f| f.1))
        .chain(std::iter::once(g.hidden));
    for list in all {
        if let Some(at) = list.iter().position(|x| x["id"] == id) {
            return (list, at);
        }
    }
    (Vec::new(), 0)
}

fn act(w: &AppWindow, kind: &str, id: &str, key: &str) {
    let mut sh = shelf();
    match key {
        "pin" => {
            if let Some(item) = find(id) {
                library::pin_and_tell(&item);
            }
            return;
        }
        "up" | "down" => {
            let (shown, at) = shown_list(kind, id);
            let to = if key == "up" {
                at.wrapping_sub(1)
            } else {
                at + 1
            };
            if to >= shown.len() {
                return;
            }
            if kind == "pin" {
                let mut pins = shown;
                let p = pins.remove(at);
                pins.insert(to, p);
                sh["pins"] = json!(pins);
            } else {
                let user = ST.with(|s| s.borrow().user.clone());
                let all = lists(&user, &library::collections());
                sh = move_playlist(&sh, &all, &shown, at, to);
            }
        }
        "hide" => {
            let on = !is_hidden(&sh, id);
            let mut rest: Vec<Value> = sh["hidden"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|h| h.as_str() != Some(bare(id)))
                .collect();
            if on {
                rest.push(json!(bare(id)));
            }
            sh["hidden"] = json!(rest);
        }
        "rename" | "delete" if id.starts_with("lib:") => {
            library::edit_collection(w, id, key == "delete");
            return;
        }
        "rename" | "delete" => {
            if let Some(list) = find(id) {
                library::edit_list(w, list, key == "delete");
            }
            return;
        }
        "folder" => return folder_menu(w, id),
        "folder:new" => {
            library::dialog_folder(w, format!("new:{id}"), String::new());
            return;
        }
        k if k.starts_with("folder:") => {
            let to = &k["folder:".len()..];
            let known = sh["folders"].as_array().is_some_and(|f| f.iter().any(|x| x["id"] == to));
            match sh["assign"].as_object_mut() {
                Some(a) if known => {
                    a.insert(id.to_string(), json!(to));
                }
                Some(a) => {
                    a.remove(id);
                }
                None => {}
            }
        }
        "rename-folder" => {
            let name = sh["folders"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|f| f["id"] == id)
                .map(|f| text(f, "name"))
                .unwrap_or_default();
            library::dialog_folder(w, id.to_string(), name);
            return;
        }
        "delete-folder" => {
            if let Some(f) = sh["folders"].as_array_mut() {
                f.retain(|x| x["id"] != id);
            }
            if let Some(a) = sh["assign"].as_object_mut() {
                a.retain(|_, v| v != id);
            }
        }
        _ => return,
    }
    shelf_save(&sh);
    library::shelf_changed();
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
    let pls = w.global::<Pls>();
    pls.on_manage(crate::playlists::open);
    let weak = w.as_weak();
    pls.on_open(move |kind, id| {
        let Some(w) = weak.upgrade() else { return };
        match kind.as_str() {
            "fav" => w.global::<Nav>().invoke_go("favorites".into()),
            "toggle" => {
                ST.with(|s| {
                    let mut s = s.borrow_mut();
                    s.show_hidden = !s.show_hidden;
                });
                render(&w);
            }
            "folder" => {
                let mut sh = shelf();
                if let Some(fs) = sh["folders"].as_array_mut() {
                    for f in fs.iter_mut().filter(|f| f["id"] == id.as_str()) {
                        let c = f["collapsed"].as_bool().unwrap_or(false);
                        f["collapsed"] = json!(!c);
                    }
                }
                shelf_save(&sh);
                render(&w);
            }
            _ => {
                if let Some(item) = find(&id) {
                    library::open_pin(&w, &item);
                }
            }
        }
    });
    let weak = w.as_weak();
    pls.on_menu(move |kind, id, x, y, ww, h| {
        if let Some(w) = weak.upgrade() {
            menu(&w, kind.as_str(), id.as_str(), [x, y, ww, h]);
        }
    });
    render(w);
    if zp::innertube::signed_in_native() {
        load_user();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_skip_pins_and_split_folders_and_hidden() {
        let sh = json!({
            "folders": [{ "id": "f1", "name": "F" }],
            "assign": { "lib:2": "f1" },
            "pins": [{ "id": "VLa" }],
            "hidden": ["b"],
        });
        let items: Vec<Value> = ["VLa", "VLb", "lib:2", "lib:3"]
            .iter()
            .map(|id| json!({ "id": id }))
            .collect();
        let g = group(&sh, &items);
        assert_eq!(g.root.len(), 1);
        assert_eq!(g.folders[0].1[0]["id"], "lib:2");
        assert_eq!(g.hidden[0]["id"], "VLb");
    }

    #[test]
    fn moving_down_writes_the_whole_order() {
        let sh = json!({ "folders": [], "assign": {} });
        let items: Vec<Value> = ["a", "b", "c"]
            .iter()
            .map(|id| json!({ "id": id }))
            .collect();
        let next = move_playlist(&sh, &items, &items, 0, 1);
        assert_eq!(next["order"], json!(["b", "a", "c"]));
    }
}
