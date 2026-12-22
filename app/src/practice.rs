// Tryb ćwiczeń w okienku efektów: utwór podzielony na wokal, perkusję, bas i resztę, każde z własnym suwakiem.
use crate::ui::{AppWindow, Fx};
use slint::{ComponentHandle, Model, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use zenith_player_lib::native_audio::{headless, set_parts};
use zenith_player_lib::{self as zp, practice};

const STEPS: i32 = 20;

struct St {
    // ćwiczony utwór; pusty przy wyłączonym trybie
    id: String,
    ready: bool,
    // co trwa i ile procent: true to pobieranie sieci
    work: Option<(bool, u32)>,
    // początek pobierania i dopisek z prędkością i czasem do końca
    since: Option<(std::time::Instant, f64)>,
    rate: String,
    // reszta, wokal, perkusja, bas; zostają do końca sesji, bo następny utwór ćwiczy się zwykle tak samo
    levels: [i32; 4],
}

thread_local! {
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    static ST: RefCell<St> = const { RefCell::new(St {
        id: String::new(),
        ready: false,
        work: None,
        since: None,
        rate: String::new(),
        levels: [STEPS; 4],
    }) };
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn current() -> String {
    headless::current_track()["id"].as_str().unwrap_or("").to_string()
}

fn send() {
    set_parts(ST.with(|s| s.borrow().levels.map(|v| v as f32 / STEPS as f32)));
}

fn hint(on: bool, work: Option<(bool, u32)>, rate: &str, missing: u64) -> String {
    match (work, missing) {
        (Some((load, p)), _) => {
            let key = if load { "karaokeDownloading" } else { "practiceSplitting" };
            tr(key).replace("{pct}", &p.to_string()) + if load { rate } else { "" }
        }
        (_, n) if !on && n > 0 => {
            let mb = n.div_ceil(1_000_000).to_string();
            format!("{} {}", tr("practiceDesc"), tr("practiceDownload").replace("{mb}", &mb))
        }
        _ => tr("practiceDesc"),
    }
}

pub fn show(w: &AppWindow) {
    let fx = w.global::<Fx>();
    let missing = practice::to_download(&current());
    ST.with(|s| {
        let s = s.borrow();
        let on = !s.id.is_empty();
        fx.set_practice_can(missing.is_some());
        fx.set_practice_on(on);
        fx.set_practice_ready(on && s.ready);
        fx.set_practice_hint(hint(on, s.work, &s.rate, missing.unwrap_or(0)).into());
        let now = fx.get_practice_levels();
        if now.row_count() != s.levels.len() {
            return fx.set_practice_levels(Rc::new(VecModel::from(s.levels.to_vec())).into());
        }
        for (i, v) in s.levels.iter().enumerate() {
            now.set_row_data(i, *v);
        }
    });
}

fn refresh() {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        show(&w);
    }
}

fn off() -> bool {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        (s.ready, s.work, s.since) = (false, None, None);
        s.rate.clear();
        !std::mem::take(&mut s.id).is_empty()
    })
}

fn toggle() {
    let ready = ST.with(|s| s.borrow().ready);
    if off() {
        practice::set("");
        if ready {
            headless::reopen();
        }
        return refresh();
    }
    let id = current();
    send();
    let load = practice::to_download(&id).is_some_and(|n| n > 0);
    let ready = practice::set(&id);
    ST.with(|s| {
        let mut s = s.borrow_mut();
        (s.id, s.ready) = (id, ready);
        s.work = (!ready).then_some((load, 0));
    });
    if ready {
        headless::reopen();
    }
    refresh();
}

/// Nowy utwór kończy ćwiczenie poprzedniego, tak jak pętlę A-B.
pub fn track_changed() {
    if ST.with(|s| s.borrow().id != current()) && off() {
        practice::set("");
    }
    refresh();
}

/// Zdarzenia „parts-…” z silnika.
pub fn on_event(p: &serde_json::Value) {
    let ours = ST.with(|s| {
        let s = s.borrow();
        !s.id.is_empty() && p["id"].as_str().is_none_or(|id| id == s.id)
    });
    if !ours {
        return;
    }
    let work = |v: Option<(bool, u32)>| ST.with(|s| s.borrow_mut().work = v);
    match p["kind"].as_str().unwrap_or("") {
        "parts-install" => {
            let of = |k: &str| p[k].as_f64().unwrap_or(0.0);
            if of("total") > 0.0 {
                ST.with(|s| {
                    let mut s = s.borrow_mut();
                    let (at, from) = *s.since.get_or_insert_with(|| (std::time::Instant::now(), of("done")));
                    s.rate = crate::vocals::rate(of("done") - from, of("total") - from, at.elapsed().as_secs_f64());
                });
                work(Some((true, (of("done") * 100.0 / of("total")) as u32)));
            }
        }
        "parts-progress" => work(Some((false, (p["value"].as_f64().unwrap_or(0.0) * 100.0) as u32))),
        "parts-ready" => {
            work(None);
            ST.with(|s| s.borrow_mut().ready = true);
            headless::reopen();
        }
        _ => {
            off();
            crate::vocals::failed(p, "practiceFailed");
        }
    }
    refresh();
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
    let fx = w.global::<Fx>();
    fx.on_practice_toggle(toggle);
    fx.on_practice_level(|track, step| {
        ST.with(|s| {
            if let Some(v) = s.borrow_mut().levels.get_mut(track.max(0) as usize) {
                *v = step.clamp(0, STEPS);
            }
        });
        send();
        refresh();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hint_names_the_download_only_before_the_first_use() {
        let mb = |s: &str| s.contains("103");
        assert!(mb(&hint(false, None, "", 102_300_000)));
        assert!(!mb(&hint(true, None, "", 102_300_000)) && !mb(&hint(false, None, "", 0)));
        assert!(hint(true, Some((false, 42)), " · 0:14", 0).contains("42"));
        assert!(hint(true, Some((true, 42)), " · 0:14", 0).ends_with(" · 0:14"));
    }
}
