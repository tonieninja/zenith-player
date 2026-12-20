// Panel „Karaoke” jak KaraokeSettings.tsx: model rozdzielania głosu, pobieranie, karta graficzna i limit miejsca.
use crate::ui::SetRow;
use std::cell::RefCell;
use zenith_player_lib::{self as zp, prefs};

const MODELS: [(&str, &str, &str); 3] = [
    ("light", "karaokeLight", "karaokeLightDesc"),
    ("balanced", "karaokeBalanced", "karaokeBalancedDesc"),
    ("best", "karaokeBest", "karaokeBestDesc"),
];
const LIMITS_MB: [u64; 6] = [256, 512, 1024, 2048, 5120, 10_240];
const MODEL_KEY: &str = "zenith_karaoke_model";
const LIMIT_KEY: &str = "zenith_karaoke_limit_mb";
const GPU_KEY: &str = "zenith_karaoke_gpu";

#[derive(Default)]
struct St {
    // wybrany, ale jeszcze niepobrany model; karaoke liczy do tego czasu poprzednim
    picked: Option<String>,
    pct: Option<u32>,
    error: String,
    used: Option<u64>,
}

thread_local! {
    static ST: RefCell<St> = RefCell::default();
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn model() -> String {
    let saved = prefs::value(MODEL_KEY).unwrap_or_default();
    if MODELS.iter().any(|m| m.0 == saved) {
        saved
    } else {
        "light".into()
    }
}

fn limit() -> u64 {
    prefs::value(LIMIT_KEY)
        .and_then(|s| s.parse().ok())
        .filter(|mb| LIMITS_MB.contains(mb))
        .unwrap_or(512)
}

fn limit_label(mb: u64) -> String {
    if mb < 1024 {
        format!("{mb} MB")
    } else {
        format!("{} GB", mb / 1024)
    }
}

fn row(id: &str) -> SetRow {
    SetRow {
        id: format!("karaoke:{id}").into(),
        sub: 1,
        ..SetRow::default()
    }
}

pub fn rows() -> Vec<SetRow> {
    let st = zp::karaoke_status_native();
    let mut rows = Vec::new();
    if !st.supported {
        rows.push(SetRow {
            desc: tr("settingNotHere").into(),
            first: true,
            last: true,
            ..row("none")
        });
        return rows;
    }
    let (picked, pct, error, used) = ST.with(|s| {
        let s = s.borrow();
        (s.picked.clone().unwrap_or_else(model), s.pct, s.error.clone(), s.used)
    });
    let used = used.unwrap_or_else(|| {
        let u = zp::karaoke_set_limit(limit());
        ST.with(|s| s.borrow_mut().used = Some(u));
        u
    });
    let (_, name, about) = MODELS.iter().find(|m| m.0 == picked).copied().unwrap_or(MODELS[0]);
    rows.push(SetRow {
        desc: tr("karaokeHow").into(),
        first: true,
        ..row("how")
    });
    rows.push(SetRow {
        kind: 2,
        name: tr("karaokeModel").into(),
        desc: tr(about).into(),
        value: tr(name).into(),
        ..row("model")
    });
    if let Some(m) = st.models.iter().find(|m| m.id == picked && !m.installed) {
        rows.push(SetRow {
            kind: 3,
            name: tr("karaokeNeedsDownload").into(),
            button: match pct {
                None => tr("karaokeDownload").replace("{mb}", &m.download_mb.to_string()),
                Some(p) => tr("karaokeDownloading").replace("{pct}", &p.to_string()),
            }
            .into(),
            disabled: pct.is_some(),
            ..row("install")
        });
    }
    if st.gpu {
        rows.push(SetRow {
            kind: 1,
            on: crate::sound::flag(GPU_KEY, true),
            name: tr("karaokeGpu").into(),
            desc: tr("karaokeGpuDesc").into(),
            ..row("gpu")
        });
    }
    if st.models.iter().any(|m| m.installed) {
        rows.push(SetRow {
            kind: 2,
            name: tr("karaokeLimit").into(),
            desc: tr("karaokeLimitDesc")
                .replace("{size}", &crate::library::format_bytes(used))
                .into(),
            value: limit_label(limit()).into(),
            ..row("limit")
        });
        rows.push(SetRow {
            kind: 3,
            name: tr("karaokeInstalled").into(),
            button: tr("karaokeRemove").into(),
            ..row("remove")
        });
    }
    if !error.is_empty() {
        rows.push(SetRow {
            desc: error.into(),
            ..row("error")
        });
    }
    rows.push(SetRow {
        desc: tr("karaokeCredit").into(),
        last: true,
        ..row("credit")
    });
    rows
}

pub fn select_of(id: &str) -> Option<(Vec<(String, String)>, String)> {
    match id {
        "karaoke:model" => Some((
            MODELS.iter().map(|m| (m.0.to_string(), tr(m.1))).collect(),
            ST.with(|s| s.borrow().picked.clone()).unwrap_or_else(model),
        )),
        "karaoke:limit" => Some((
            LIMITS_MB.iter().map(|mb| (mb.to_string(), limit_label(*mb))).collect(),
            limit().to_string(),
        )),
        _ => None,
    }
}

pub fn choose(id: &str, value: &str) -> bool {
    match id {
        "karaoke:model" => {
            let installed = zp::karaoke_status_native()
                .models
                .iter()
                .any(|m| m.id == value && m.installed);
            if installed {
                prefs::put(MODEL_KEY, value);
            }
            ST.with(|s| s.borrow_mut().picked = Some(value.to_string()));
        }
        "karaoke:limit" => {
            prefs::put(LIMIT_KEY, value);
            let used = zp::karaoke_set_limit(limit());
            ST.with(|s| s.borrow_mut().used = Some(used));
        }
        _ => return false,
    }
    true
}

pub fn toggle(id: &str) -> bool {
    if id != "karaoke:gpu" {
        return false;
    }
    let on = crate::sound::flag(GPU_KEY, true);
    prefs::put(GPU_KEY, if on { "0" } else { "1" });
    true
}

pub fn press(id: &str) -> bool {
    match id {
        "karaoke:install" => {
            let picked = ST.with(|s| {
                let mut s = s.borrow_mut();
                s.error.clear();
                s.pct = Some(0);
                s.picked.clone().unwrap_or_else(model)
            });
            zp::rt::spawn(async move {
                let r = zp::karaoke_install_native(&picked).await;
                let _ = slint::invoke_from_event_loop(move || {
                    ST.with(|s| {
                        let mut s = s.borrow_mut();
                        s.pct = None;
                        match r {
                            Ok(()) => prefs::put(MODEL_KEY, &picked),
                            Err(e) => s.error = crate::toast::error_text(&e),
                        }
                    });
                    crate::settings::refresh();
                });
            });
        }
        "karaoke:remove" => {
            zp::karaoke_remove_all();
            ST.with(|s| s.borrow_mut().used = Some(0));
        }
        _ => return false,
    }
    true
}

/// Zdarzenie „zenith-karaoke” z silnika: postęp pobierania modelu.
pub fn on_event(payload: &serde_json::Value) {
    if payload["kind"] != "install" {
        return;
    }
    let (done, total) = (payload["done"].as_f64().unwrap_or(0.0), payload["total"].as_f64().unwrap_or(0.0));
    if total <= 0.0 {
        return;
    }
    let pct = (done / total * 100.0).floor() as u32;
    let changed = ST.with(|s| {
        let mut s = s.borrow_mut();
        let changed = s.pct.is_some() && s.pct != Some(pct);
        if s.pct.is_some() {
            s.pct = Some(pct);
        }
        changed
    });
    if changed && crate::settings::is_open("karaoke") {
        crate::settings::refresh();
    }
}
