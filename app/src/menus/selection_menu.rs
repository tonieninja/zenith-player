use crate::menus::track_menu::{hide, item};
use crate::notifications::toast::{self, Tone};
use crate::player::queue::tracks_label;
use crate::ui::{AppWindow, Coll, Lib, Menu, Queue, Results};
use serde_json::Value;
use slint::{ComponentHandle, Model};
use zenith_player_lib as zp;

const ACTS: [&str; 10] =
    ["next", "queue", "like", "remove", "hide-here", "hide-all", "download", "export", "tags", "collection:new"];

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn id(t: &Value) -> &str {
    t["id"].as_str().unwrap_or("")
}

fn unpick(w: &AppWindow, src: &str) {
    match src {
        "queue" => w.global::<Queue>().invoke_unpick(),
        "collection" => w.global::<Coll>().invoke_unpick(),
        "results" => w.global::<Results>().invoke_unpick(),
        _ => w.global::<Lib>().invoke_unpick(),
    }
}

fn remove(w: &AppWindow, src: &str) {
    match src {
        "queue" => w.global::<Queue>().invoke_remove_picked(),
        "collection" => w.global::<Coll>().invoke_remove_picked(),
        _ => w.global::<Lib>().invoke_remove_picked(),
    }
}

pub fn at(src: &str, i: usize) -> Option<Vec<Value>> {
    let (rows, tracks) = match src {
        "queue" => crate::player::queue::picked(),
        "collection" => crate::views::collection::picked_rows(),
        "library" => crate::library::picked_rows(),
        "results" => crate::views::search_results::picked_rows(),
        _ => return None,
    };
    (tracks.len() > 1 && rows.contains(&i)).then_some(tracks)
}

pub fn open(w: &AppWindow, src: &str, tracks: Vec<Value>, anchor: [f32; 4]) {
    let head = zp::i18n::upper(&tr("pmSelected").replace("{n}", &tracks.len().to_string()));
    let liked = tracks.iter().all(|t| crate::library::favorites::rating(id(t)).0);
    let (removal, list) = match src {
        "queue" => (tr("removeFromQueue"), None),
        "collection" => (crate::views::collection::remove_label().unwrap_or_default(), crate::views::collection::list_ref()),
        "results" => (String::new(), None),
        _ => (w.global::<Lib>().get_remove_label().to_string(), crate::library::list_ref()),
    };
    let heart = tr(if liked { "ctxRemoveFav" } else { "save" });
    let mut items = vec![item("next", &head, tr("ctxPlayNext")), item("queue", &head, tr("ctxAddToQueue"))];
    if heart != removal {
        items.push(item("like", &head, heart));
    }
    if !removal.is_empty() {
        items.push(item("remove", &head, removal));
    }
    if list.is_some() {
        items.push(item("hide-here", &head, tr("ctxHideHere")));
    }
    items.push(item("hide-all", &head, tr("ctxHideEverywhere")));
    if src == "library" && crate::library::on_downloads() {
        items.push(item("export", crate::menus::popup_menu::SEP, tr("dlExportOne")));
    } else if tracks.iter().any(|t| crate::player::now_playing::can_download(id(t)) || crate::integrations::spotify::is_track(t)) {
        items.push(item("download", crate::menus::popup_menu::SEP, tr("ctxDownload")));
    }
    if tracks.iter().all(|t| crate::player::now_playing::track_id(id(t)) || crate::integrations::spotify::is_track(t)) {
        items.push(item("tags", crate::menus::popup_menu::SEP, tr("ctxTags")));
    }
    items.extend(crate::library::add_items(&tracks));
    let src = src.to_string();
    let keep = |k: &str| !ACTS.contains(&k);
    crate::menus::popup_menu::open_keeping(w, "track", anchor, items, keep, move |w, key| {
        let (key, all) = (key.to_string(), tracks.clone());
        match key.as_str() {
            "next" | "queue" => {
                let label = tracks_label(all.len());
                crate::library::enqueue(all, label, key == "next");
                unpick(w, &src);
            }
            "remove" => remove(w, &src),
            "like" => {
                crate::integrations::spotify::settled(w, all, move |_, t| like(t, !liked));
                unpick(w, &src);
            }
            "hide-here" | "hide-all" => {
                unpick(w, &src);
                hide(&all, list.clone().filter(|_| key == "hide-here"));
            }
            "download" => {
                crate::integrations::spotify::settled(w, all, |_, t| {
                    toast::push(&tr("dlStarted").replace("{title}", &tracks_label(t.len())), Tone::Info);
                    crate::library::downloads::all(String::new(), t);
                });
                unpick(w, &src);
            }
            "export" => crate::library::downloads::export(all.iter().map(|t| id(t).to_string()).collect()),
            "tags" => crate::integrations::spotify::settled(w, all, |w, t| crate::dialogs::form_dialog::tags(w, &t)),
            _ if key != "collection:new" && !crate::menus::popup_menu::mark(w, &key) => {}
            _ => {
                let rows = w.global::<Menu>().get_items();
                let name = rows.iter().find(|m| m.key == key.as_str()).map(|m| m.label.to_string()).unwrap_or_default();
                crate::library::add_chosen(w, &key, &name, all);
            }
        }
    });
}

pub(crate) fn like(tracks: Vec<Value>, on: bool) {
    let (done, places, text) = match on {
        true => (crate::library::favorites::like(&tracks), Vec::new(), tr("pmAdded").replace("{name}", &tr("favs"))),
        false => {
            let places = crate::library::favorites::unlike(&tracks);
            (tracks, places, tr("pmRemoved"))
        }
    };
    if done.is_empty() {
        return;
    }
    let text = text.replace("{count}", &tracks_label(done.len()));
    toast::push_action(&text, Tone::Success, 6000, &tr("undo"), move |_| {
        if on {
            crate::library::favorites::unlike(&done);
        } else {
            crate::library::favorites::relike(&done, &places);
        }
    });
}
