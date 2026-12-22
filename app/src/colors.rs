// Panel „Kolory”: źródło kolorów w kafelkach i dwa kolory własne.
use crate::ui::{SetRow, SetTile};
use slint::{ModelRc, VecModel};
use std::cell::RefCell;
use zenith_player_lib::{self as zp, prefs};

const SOURCE: &str = "zenith_color_source";
pub const PRIMARY: &str = "zenith_color_primary";

thread_local! {
    // motywy ze sklepu; None, zanim ktoś otworzy panel „Kolory”
    static LOOKS: RefCell<Option<Vec<zp::store::Look>>> = const { RefCell::new(None) };
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn key(primary: bool) -> &'static str {
    if primary {
        PRIMARY
    } else {
        "zenith_color_secondary"
    }
}

fn row(id: &str) -> SetRow {
    SetRow {
        id: format!("colors:{id}").into(),
        sub: 1,
        ..SetRow::default()
    }
}

/// Zapisany kolor albo domyślny motywu.
fn now(primary: bool) -> slint::Color {
    let code = prefs::value(key(primary))
        .and_then(|v| hex(&v))
        .unwrap_or_else(|| crate::appearance::default_color(primary));
    crate::pick::color_of(&code).unwrap_or_default()
}

fn color_row(primary: bool) -> SetRow {
    let saved = prefs::value(key(primary)).unwrap_or_default();
    let (name, desc) = if primary {
        ("colorPrimary", "colorPrimaryDesc")
    } else {
        ("colorSecondary", "colorSecondaryDesc")
    };
    SetRow {
        kind: 5,
        name: tr(name).into(),
        desc: tr(desc).into(),
        value: saved.as_str().into(),
        swatch: now(primary),
        button: crate::appearance::default_color(primary).into(),
        button_2: if saved.is_empty() { String::new() } else { tr("colorDefault") }.into(),
        ..row(if primary { "primary" } else { "secondary" })
    }
}

fn shown(l: &zp::store::Look) -> bool {
    let is = |k: &str, v: &str| prefs::value(k).as_deref() == Some(v);
    is(SOURCE, "own")
        && is(PRIMARY, &l.primary)
        && is(key(false), &l.secondary)
        && prefs::value("zenith_skin").unwrap_or_default() == l.skin
        && crate::appearance::is_light() == l.light
}

/// Motywy ze sklepu; bez sieci albo bez sklepu po prostu ich nie widać.
fn looks() -> Vec<SetTile> {
    let Some(all) = LOOKS.with(|l| l.borrow().clone()) else {
        LOOKS.with(|l| *l.borrow_mut() = Some(Vec::new()));
        zp::rt::spawn(async {
            let Ok(Some(f)) = zp::store::file().await else { return };
            let good = |l: &zp::store::Look| [&l.primary, &l.secondary].iter().all(|c| hex(c).as_ref() == Some(c));
            let all = f.themes.into_iter().filter(good).collect();
            let _ = slint::invoke_from_event_loop(move || {
                LOOKS.with(|l| *l.borrow_mut() = Some(all));
                crate::settings::refresh();
            });
        });
        return Vec::new();
    };
    let color = |c: &str| crate::pick::color_of(c).unwrap_or_default();
    all.iter()
        .map(|l| SetTile {
            name: l.name.as_str().into(),
            a: color(if l.light { "#ffffff" } else { "#0b0d14" }),
            b: color(&l.primary),
            c: color(&l.secondary),
            swatch: true,
            on: shown(l),
            ..Default::default()
        })
        .collect()
}

pub fn rows() -> Vec<SetRow> {
    let tiles: Vec<SetTile> = crate::appearance::color_tiles();
    let mut rows = vec![
        SetRow {
            name: tr("colorSource").into(),
            desc: tr("colorSourceDesc").into(),
            first: true,
            ..row("head")
        },
        SetRow {
            kind: 10,
            tiles: ModelRc::new(VecModel::from(tiles)),
            ..row("source")
        },
    ];
    let looks = looks();
    if !looks.is_empty() {
        rows.push(SetRow {
            name: tr("storeThemes").into(),
            desc: tr("storeThemesDesc").into(),
            ..row("looks-head")
        });
        rows.push(SetRow {
            kind: 10,
            tiles: ModelRc::new(VecModel::from(looks)),
            ..row("looks")
        });
    }
    let (primary, secondary) = crate::appearance::color_rows_shown();
    if primary {
        rows.push(color_row(true));
    }
    if secondary {
        rows.push(color_row(false));
    }
    if let Some(r) = rows.last_mut() {
        r.last = true;
    }
    rows
}

pub fn item(id: &str, i: usize) -> bool {
    if id == "colors:looks" {
        if let Some(l) = LOOKS.with(|l| l.borrow().as_ref()?.get(i).cloned()) {
            prefs::put(SOURCE, "own");
            prefs::put(PRIMARY, &l.primary);
            prefs::put(key(false), &l.secondary);
            crate::settings::pick_value("theme", if l.light { "light" } else { "dark" });
            crate::settings::pick_value("skin", if l.skin.is_empty() { "zenith" } else { &l.skin });
        }
        return true;
    }
    if id != "colors:source" {
        return false;
    }
    if let Some(src) = crate::appearance::tile_source(i) {
        prefs::put(SOURCE, src);
        crate::appearance::repaint();
    }
    true
}

/// #rrggbb albo rrggbb; inny tekst czeka, aż użytkownik skończy pisać.
pub fn hex(v: &str) -> Option<String> {
    let d = v.trim().trim_start_matches('#');
    (d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("#{}", d.to_lowercase()))
}

/// Pole koloru: poprawny kod od razu barwi okno, bez przerysowania listy (pole trzyma kursor).
pub fn text(id: &str, value: &str) -> bool {
    let primary = match id {
        "colors:primary" => true,
        "colors:secondary" => false,
        _ => return false,
    };
    if let Some(h) = hex(value) {
        prefs::put(key(primary), &h);
        crate::appearance::repaint();
        crate::settings::patch(id, |r| r.swatch = now(primary));
    }
    true
}

/// „Domyślny” przy polu koloru albo próbka.
pub fn press(id: &str, which: i32) -> bool {
    let primary = match id {
        "colors:primary" => true,
        "colors:secondary" => false,
        _ => return false,
    };
    if which == 3 {
        if let Some(w) = crate::settings::window() {
            let title = if primary { "colorPrimary" } else { "colorSecondary" };
            crate::pick::color(&w, key(primary), title, now(primary));
        }
    }
    if which == 2 {
        prefs::clear(key(primary));
        crate::appearance::repaint();
    }
    true
}

#[cfg(test)]
mod tests {
    #[test]
    fn hex_colors_need_six_digits() {
        assert_eq!(super::hex("#A1b2C3").as_deref(), Some("#a1b2c3"));
        assert_eq!(super::hex("a1b2c3").as_deref(), Some("#a1b2c3"));
        assert_eq!(super::hex("#abc"), None);
    }
}
