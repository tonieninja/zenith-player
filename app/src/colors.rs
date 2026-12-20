// Panel „Kolory” jak ColorOptions: źródło kolorów w kafelkach i dwa kolory własne.
use crate::ui::{SetRow, SetTile};
use slint::{ModelRc, VecModel};
use zenith_player_lib::{self as zp, prefs};

const SOURCE: &str = "zenith_color_source";

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn key(primary: bool) -> &'static str {
    if primary {
        "zenith_color_primary"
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

// shortcut: kolor wpisuje się jako #rrggbb; okno wyboru koloru systemu dojdzie razem z dostępnością w etapie 5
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
        button: crate::appearance::default_color(primary).into(),
        button_2: if saved.is_empty() { String::new() } else { tr("colorDefault") }.into(),
        ..row(if primary { "primary" } else { "secondary" })
    }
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
fn hex(v: &str) -> Option<String> {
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
    }
    true
}

/// „Domyślny” przy polu koloru.
pub fn press(id: &str, which: i32) -> bool {
    let primary = match id {
        "colors:primary" => true,
        "colors:secondary" => false,
        _ => return false,
    };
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
