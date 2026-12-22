// Panel „Blokuj wykonawców”: podpowiedź, bieżący wykonawca, pole z „Dodaj” i lista.
use crate::ui::{SetItem, SetRow};
use slint::{ModelRc, VecModel};
use std::cell::RefCell;
use zenith_player_lib::{self as zp, filters, native_audio::headless, prefs};

thread_local! {
    static DRAFT: RefCell<String> = const { RefCell::new(String::new()) };
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn save(list: &[String]) {
    prefs::put(filters::BLOCKED_KEY, &serde_json::to_string(list).unwrap_or_default());
}

/// Pierwszy wykonawca grającego utworu bez dopisków w rodzaju „• 3M plays”.
fn current() -> String {
    let artist = headless::with_queue(|q, i| {
        q.get(i)
            .and_then(|t| t["artist"].as_str())
            .unwrap_or("")
            .to_string()
    });
    let first = artist.split(" • ").next().unwrap_or("");
    first
        .split([','])
        .next()
        .unwrap_or("")
        .split(" & ")
        .next()
        .unwrap_or("")
        .trim()
        .to_string()
}

fn add(name: &str) -> bool {
    let n = name.trim();
    let mut list = filters::blocked();
    if n.is_empty() || list.iter().any(|x| x.to_lowercase() == n.to_lowercase()) {
        return false;
    }
    list.push(n.to_string());
    save(&list);
    crate::filters_changed();
    true
}

pub fn rows() -> Vec<SetRow> {
    let sub = |id: &str| SetRow {
        id: format!("block-artists:{id}").into(),
        sub: 1,
        ..SetRow::default()
    };
    let list = filters::blocked();
    let mut rows = vec![SetRow {
        desc: tr("baHint").into(),
        ..sub("hint")
    }];
    let now = current();
    if !now.is_empty() && !filters::is_blocked(&now, &list) {
        rows.push(SetRow {
            kind: 3,
            button: tr("baBlockCurrent").replace("{artist}", &now).into(),
            ..sub("current")
        });
    }
    rows.push(SetRow {
        kind: 5,
        value: DRAFT.with(|d| d.borrow().clone()).into(),
        button: tr("baPlaceholder").into(),
        button_2: tr("baAdd").into(),
        ..sub("add")
    });
    let remove = tr("baRemove");
    let items: Vec<SetItem> = list
        .iter()
        .map(|name| SetItem {
            title: name.as_str().into(),
            note: "".into(),
            button: remove.as_str().into(),
            ..SetItem::default()
        })
        .collect();
    rows.push(SetRow {
        desc: if items.is_empty() {
            tr("baEmpty").into()
        } else {
            "".into()
        },
        items: ModelRc::new(VecModel::from(items)),
        ..sub("list")
    });
    if let Some(r) = rows.first_mut() {
        r.first = true;
    }
    if let Some(r) = rows.last_mut() {
        r.last = true;
    }
    rows
}

pub fn text(value: &str) {
    DRAFT.with(|d| *d.borrow_mut() = value.to_string());
}

/// Przycisk panelu; true, gdy lista się zmieniła i panel trzeba przerysować.
pub fn press(id: &str) -> bool {
    match id {
        "block-artists:current" => {
            let changed = add(&current());
            if changed && crate::settings::plugin_on("block-artists") {
                zp::tray_action("next");
            }
            changed
        }
        "block-artists:add" => {
            let draft = DRAFT.with(|d| std::mem::take(&mut *d.borrow_mut()));
            add(&draft);
            true
        }
        _ => false,
    }
}

/// Pierwszy wykonawca; „A, B” i „A & B” rozstrzyga nazwa z jego strony.
pub fn block_of(t: &serde_json::Value) {
    let first = t["artist"].as_str().unwrap_or("").split(" • ").next().unwrap_or("").trim().to_string();
    if !first.contains(',') && !first.contains(" & ") {
        return block(first);
    }
    let id = t["id"].as_str().unwrap_or("").to_string();
    let known = t["artistId"].as_str().filter(|a| !a.is_empty()).map(str::to_string);
    let task = zp::rt::spawn(async move {
        let aid = match known {
            Some(a) => Some(a),
            None => zp::innertube::track_refs_native(id).await.ok().and_then(|r| r["artistId"].as_str().map(str::to_string)),
        };
        let page = match aid {
            Some(a) => zp::innertube::artist_native(a).await.ok(),
            None => None,
        };
        page.and_then(|p| p["header"]["name"].as_str().map(|n| n.trim().to_string()))
    });
    let _ = slint::spawn_local(async move {
        let name = task.await.ok().flatten().filter(|n| !n.is_empty());
        block(name.unwrap_or(first));
    });
}

fn block(name: String) {
    if name.is_empty() {
        return;
    }
    let before = (filters::blocked(), crate::settings::plugin_on("block-artists"));
    let mut list = before.0.clone();
    let added = !filters::is_blocked(&name, &list);
    if added {
        list.push(name.clone());
    }
    save(&list);
    crate::settings::set_plugin_on("block-artists", true);
    let now = headless::current_track();
    if filters::is_blocked(now["artist"].as_str().unwrap_or(""), std::slice::from_ref(&name)) {
        zp::tray_action("next");
    }
    crate::filters_changed();
    let text = tr("artistBlocked").replace("{artist}", &name);
    crate::toast::push_action(&text, crate::toast::Tone::Success, 6000, &tr("undo"), move |_| {
        // od blokady lista mogła się zmienić, więc schodzi z niej tylko ten wykonawca
        let mut list = filters::blocked();
        list.retain(|x| !added || *x != name);
        save(&list);
        if list == before.0 {
            crate::settings::set_plugin_on("block-artists", before.1);
        }
        crate::filters_changed();
    });
}

pub fn remove(i: usize) {
    let mut list = filters::blocked();
    if i < list.len() {
        list.remove(i);
        save(&list);
        crate::filters_changed();
    }
}
