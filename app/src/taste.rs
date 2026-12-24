// Panel „Twój gust”: wykonawcy z pytania YouTube Music, zaznaczeni kształtują polecenia.
use crate::toast::Tone;
use crate::ui::{SetRow, SetTile};
use serde_json::Value;
use slint::{Image, ModelRc, VecModel};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use zenith_player_lib::{self as zp};

struct Pick {
    name: String,
    cover: String,
    selection: String,
    impression: String,
}

thread_local! {
    // None: jeszcze nie pobrane; Some(pusta): YouTube nic nie zaproponował
    static PICKS: RefCell<Option<Vec<Pick>>> = const { RefCell::new(None) };
    static LOADING: Cell<bool> = const { Cell::new(false) };
    static FAILED: Cell<bool> = const { Cell::new(false) };
    static ON: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static COVERS: RefCell<HashMap<String, Image>> = RefCell::default();
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn row(id: &str) -> SetRow {
    SetRow {
        id: format!("music-taste:{id}").into(),
        sub: 1,
        ..SetRow::default()
    }
}

fn load() {
    if LOADING.replace(true) {
        return;
    }
    zp::rt::spawn(async {
        let got = zp::innertube::taste_native().await;
        let failed = got.is_err();
        let picks: Vec<Pick> = got
            .ok()
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .map(|p: &Value| Pick {
                name: p["name"].as_str().unwrap_or_default().into(),
                cover: p["cover"].as_str().unwrap_or_default().into(),
                selection: p["selection"].as_str().unwrap_or_default().into(),
                impression: p["impression"].as_str().unwrap_or_default().into(),
            })
            .filter(|p| !p.selection.is_empty())
            .collect();
        let urls: Vec<String> = picks.iter().map(|p| p.cover.clone()).collect();
        let _ = slint::invoke_from_event_loop(move || {
            LOADING.set(false);
            FAILED.set(failed);
            PICKS.with(|s| *s.borrow_mut() = Some(picks));
            crate::settings::refresh();
            covers(urls);
        });
    });
}

// okładki dochodzą jedna po drugiej, siatka odświeża się po każdej paczce
fn covers(urls: Vec<String>) {
    zp::rt::spawn(async move {
        for chunk in urls.chunks(8) {
            let mut got = Vec::new();
            for url in chunk.iter().filter(|u| !u.is_empty()) {
                if let Ok(b) = zp::cover_cache::get(144, url.clone()).await {
                    if let Some(px) = crate::covers::fit(&b, 144, 144, 1.0) {
                        got.push((url.clone(), px));
                    }
                }
            }
            let _ = slint::invoke_from_event_loop(move || {
                COVERS.with(|c| {
                    let mut c = c.borrow_mut();
                    for (url, px) in got {
                        c.insert(url, Image::from_rgb8(px));
                    }
                });
                crate::settings::refresh();
            });
        }
    });
}

pub fn rows() -> Vec<SetRow> {
    let mut rows = Vec::new();
    let tiles: Option<Vec<SetTile>> = PICKS.with(|p| {
        let on = ON.with(|o| o.borrow().clone());
        p.borrow().as_ref().map(|list| {
            list.iter()
                .map(|p| SetTile {
                    name: p.name.as_str().into(),
                    on: on.contains(&p.selection),
                    img: COVERS.with(|c| c.borrow().get(&p.cover).cloned().unwrap_or_default()),
                    ..SetTile::default()
                })
                .collect()
        })
    });
    match tiles {
        None => {
            load();
            rows.push(SetRow {
                desc: tr("loadingMore").into(),
                ..row("status")
            });
        }
        Some(_) if FAILED.get() => rows.push(SetRow {
            kind: 3,
            desc: tr("loadFailed").into(),
            button: tr("retry").into(),
            ..row("retry")
        }),
        Some(t) if t.is_empty() => rows.push(SetRow {
            desc: tr("tasteEmpty").into(),
            ..row("status")
        }),
        Some(t) => {
            let picked = t.iter().any(|t| t.on);
            rows.push(SetRow {
                kind: 11,
                name: tr("tasteTitle").into(),
                tiles: ModelRc::new(VecModel::from(t)),
                ..row("picks")
            });
            rows.push(SetRow {
                kind: 3,
                button: tr("libSave").into(),
                primary: true,
                disabled: !picked || BUSY.get(),
                ..row("save")
            });
        }
    }
    if let Some(r) = rows.first_mut() {
        r.first = true;
    }
    if let Some(r) = rows.last_mut() {
        r.last = true;
    }
    rows
}

pub fn item(id: &str, i: usize) -> bool {
    if id != "music-taste:picks" {
        return false;
    }
    let sel = PICKS.with(|p| {
        p.borrow()
            .as_ref()
            .and_then(|l| l.get(i).map(|p| p.selection.clone()))
    });
    if let Some(sel) = sel {
        ON.with(|o| {
            let mut o = o.borrow_mut();
            match o.iter().position(|s| *s == sel) {
                Some(at) => {
                    o.remove(at);
                }
                None => o.push(sel),
            }
        });
    }
    true
}

pub fn press(id: &str) -> bool {
    if id == "music-taste:retry" {
        PICKS.set(None);
        return true;
    }
    if id != "music-taste:save" {
        return false;
    }
    let picked = ON.with(|o| o.borrow().clone());
    if picked.is_empty() || BUSY.replace(true) {
        return true;
    }
    let shown: Vec<String> = PICKS.with(|p| {
        p.borrow()
            .as_ref()
            .map(|l| l.iter().map(|p| p.impression.clone()).collect())
            .unwrap_or_default()
    });
    zp::rt::spawn(async move {
        let saved = zp::innertube::taste_save_native(shown, picked).await;
        let _ = slint::invoke_from_event_loop(move || {
            BUSY.set(false);
            match saved {
                Ok(()) => {
                    crate::toast::push(&tr("tasteSaved"), Tone::Success);
                    ON.with(|o| o.borrow_mut().clear());
                    // pytanie zmienia się po zapisie, a strona główna liczy polecenia od nowa
                    PICKS.with(|p| *p.borrow_mut() = None);
                    crate::home::load();
                }
                Err(e) => crate::toast::push(&crate::toast::error_text(&e), Tone::Error),
            }
            crate::settings::refresh();
        });
    });
    true
}
