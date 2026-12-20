// Panel „Blokuj wykonawców” jak BlockArtistsSettings.tsx: podpowiedź, bieżący wykonawca, pole z „Dodaj” i lista.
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

pub fn remove(i: usize) {
    let mut list = filters::blocked();
    if i < list.len() {
        list.remove(i);
        save(&list);
    }
}
