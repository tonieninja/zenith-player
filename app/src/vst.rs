// Ustawienia „Wtyczki VST3”: łańcuch efektów na wyjściu, szukanie na dysku i okna samych wtyczek.
use crate::ui::SetRow;
use std::cell::RefCell;
use zenith_player_lib::{self as zp, native_audio::vst};

const ID: &str = "vst";

#[derive(Default)]
struct St {
    looking: bool,
    found: Option<Vec<vst::Found>>,
}

thread_local! {
    static ST: RefCell<St> = RefCell::default();
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn error(raw: &str) -> String {
    match raw {
        "safe mode" => tr("vstSafe"),
        "not stereo" => tr("vstStereo"),
        _ => format!("{} ({raw})", tr("vstFailed")),
    }
}

/// Główny wiersz: przełącznik całego łańcucha.
pub fn fill(r: &mut SetRow) {
    let chain = vst::chain();
    if !chain.is_empty() {
        r.kind = 1;
        r.on = chain.iter().any(|p| p.0.on);
    }
}

pub fn has(entry: &str) -> bool {
    entry == ID && cfg!(windows)
}

pub fn rows(entry: &str) -> Option<Vec<SetRow>> {
    if !has(entry) {
        return None;
    }
    let chain = vst::chain();
    let mut rows: Vec<SetRow> = chain
        .iter()
        .enumerate()
        .map(|(i, (p, err))| SetRow {
            id: format!("{ID}:{i}").into(),
            sub: 1,
            kind: 3,
            name: p.what.name.as_str().into(),
            desc: p.what.vendor.as_str().into(),
            button: tr("openAction").into(),
            button_2: tr("baRemove").into(),
            disabled: !p.on || err.is_some(),
            note: err.as_deref().map(error).unwrap_or_default().into(),
            tone: 2,
            ..SetRow::default()
        })
        .collect();
    if chain.len() < vst::MAX {
        let add = SetRow {
            id: format!("{ID}:add").into(),
            sub: 1,
            name: tr("vstAdd").into(),
            ..SetRow::default()
        };
        rows.push(ST.with(|s| {
            let s = s.borrow();
            match &s.found {
                Some(f) if !f.is_empty() => SetRow {
                    kind: 2,
                    value: tr("vstPick").into(),
                    ..add
                },
                found => SetRow {
                    kind: 3,
                    button: tr(if s.looking { "vstLooking" } else { "vstLook" }).into(),
                    disabled: s.looking,
                    note: if found.is_some() { tr("vstNone") } else { String::new() }.into(),
                    ..add
                },
            }
        }));
    }
    rows[0].first = true;
    if let Some(r) = rows.last_mut() {
        r.last = true;
    }
    Some(rows)
}

/// Przełącznik całego łańcucha; ustawienia każdej wtyczki zostają.
pub fn toggle(id: &str) -> bool {
    if id != ID {
        return false;
    }
    let mut chain: Vec<vst::Saved> = vst::chain().into_iter().map(|p| p.0).collect();
    let on = !chain.iter().any(|p| p.on);
    chain.iter_mut().for_each(|p| p.on = on);
    vst::set(chain);
    true
}

pub fn press(id: &str, which: i32, refresh: fn()) -> bool {
    let Some(what) = id.strip_prefix("vst:") else {
        return false;
    };
    if what == "add" {
        ST.with(|s| s.borrow_mut().looking = true);
        std::thread::spawn(move || {
            let found = vst::scan();
            let _ = slint::invoke_from_event_loop(move || {
                ST.with(|s| *s.borrow_mut() = St { looking: false, found: Some(found) });
                refresh();
            });
        });
    } else if let Ok(i) = what.parse::<usize>() {
        if which == 2 {
            let now = || vst::chain().into_iter().map(|p| p.0).collect::<Vec<_>>();
            let mut chain = now();
            if i < chain.len() {
                // z wtyczką znikają też jej pokrętła, więc pomyłka kosztowałaby ustawianie od nowa
                let gone = chain.remove(i);
                vst::set(chain);
                let text = tr("pmRemoved").replace("{count}", &gone.what.name);
                let undo = move |_: &crate::ui::AppWindow| {
                    let mut chain = now();
                    if chain.len() < vst::MAX {
                        chain.insert(i.min(chain.len()), gone.clone());
                        vst::set(chain);
                    }
                };
                crate::toast::push_action(&text, crate::toast::Tone::Success, 6000, &tr("undo"), undo);
            }
        } else {
            vst::show(i);
        }
    }
    true
}

pub fn select_of(id: &str) -> Option<(Vec<(String, String)>, String)> {
    if id != "vst:add" {
        return None;
    }
    let here: Vec<vst::Found> = vst::chain().into_iter().map(|p| p.0.what).collect();
    let name = |f: &vst::Found| match f.vendor.as_str() {
        "" => f.name.clone(),
        v => format!("{v} · {}", f.name),
    };
    let all = ST.with(|s| {
        let s = s.borrow();
        let all = s.found.iter().flatten().enumerate();
        all.filter(|(_, f)| !here.contains(f)).map(|(i, f)| (i.to_string(), name(f))).collect()
    });
    Some((all, String::new()))
}

pub fn choose(id: &str, value: &str) -> bool {
    if id != "vst:add" {
        return false;
    }
    let what = ST.with(|s| s.borrow().found.as_ref()?.get(value.parse::<usize>().ok()?).cloned());
    if let Some(what) = what {
        let mut chain: Vec<vst::Saved> = vst::chain().into_iter().map(|p| p.0).collect();
        chain.push(vst::Saved { what, on: true, state: Default::default() });
        vst::set(chain);
    }
    true
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn a_found_plugin_becomes_a_choice() {
        let one = vst::Found { path: "a.vst3".into(), cid: "0".repeat(32), name: "Q".into(), vendor: "F".into() };
        assert_eq!(rows(ID).unwrap()[0].kind, 3);
        ST.with(|s| s.borrow_mut().found = Some(vec![one]));
        assert_eq!(rows(ID).unwrap()[0].kind, 2);
        assert_eq!(select_of("vst:add").unwrap().0, [("0".to_string(), "F · Q".to_string())]);
        assert!(rows("equalizer").is_none() && select_of("theme").is_none());
    }
}
