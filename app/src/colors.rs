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

/// Zapisany kolor albo domyślny motywu.
fn now(primary: bool) -> slint::Color {
    let code = prefs::value(key(primary))
        .and_then(|v| hex(&v))
        .unwrap_or_else(|| crate::appearance::default_color(primary));
    let n = u32::from_str_radix(code.trim_start_matches('#'), 16).unwrap_or(0);
    slint::Color::from_argb_encoded(0xff00_0000 | n)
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
        crate::settings::patch(id, |r| r.swatch = now(primary));
    }
    true
}

/// Okno koloru systemu; czeka na wybór poza wątkiem okna. None = zamknięte bez wyboru.
#[cfg(windows)]
fn dialog(owner: isize, start: slint::Color) -> Option<String> {
    use windows::Win32::Foundation::{COLORREF, HWND};
    use windows::Win32::UI::Controls::Dialogs::{ChooseColorW, CC_ANYCOLOR, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW};
    // 16 pól „kolory niestandardowe” okna, zapamiętane do końca programu
    static CUSTOM: std::sync::Mutex<[COLORREF; 16]> = std::sync::Mutex::new([COLORREF(0xff_ffff); 16]);
    let mut custom = CUSTOM.lock().unwrap_or_else(|p| p.into_inner());
    let [r, g, b] = [start.red(), start.green(), start.blue()].map(u32::from);
    let mut c = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: HWND(owner as *mut _),
        rgbResult: COLORREF(r | g << 8 | b << 16),
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN | CC_ANYCOLOR,
        ..Default::default()
    };
    // SAFETY: struktura i tablica kolorów żyją do końca wywołania
    let ok = unsafe { ChooseColorW(&mut c) }.as_bool();
    let [r, g, b, _] = c.rgbResult.0.to_le_bytes();
    ok.then(|| format!("#{r:02x}{g:02x}{b:02x}"))
}

// shortcut: bez okna koloru na Linuksie i macOS zostaje wpisanie #rrggbb; portal i NSColorPanel, gdy ktoś poprosi
fn pick(primary: bool) {
    #[cfg(windows)]
    {
        let Some(owner) = crate::settings::window().and_then(|w| crate::chrome::hwnd_of(&w)) else {
            return;
        };
        let (owner, start) = (owner.0 as isize, now(primary));
        let task = zp::rt::spawn_blocking(move || dialog(owner, start));
        let _ = slint::spawn_local(async move {
            if let Ok(Some(code)) = task.await {
                prefs::put(key(primary), &code);
                crate::appearance::repaint();
                crate::settings::refresh();
            }
        });
    }
    #[cfg(not(windows))]
    let _ = primary;
}

/// „Domyślny” przy polu koloru albo próbka.
pub fn press(id: &str, which: i32) -> bool {
    let primary = match id {
        "colors:primary" => true,
        "colors:secondary" => false,
        _ => return false,
    };
    if which == 3 {
        pick(primary);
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
