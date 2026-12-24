// Panel „Kolory”: źródło kolorów w kafelkach i dwa kolory własne.
use crate::ui::{SetRow, SetTile};
use slint::{ModelRc, VecModel};
use std::cell::RefCell;
use zenith_player_lib::store::Look;
use zenith_player_lib::{self as zp, prefs};

const SOURCE: &str = "zenith_color_source";
pub const PRIMARY: &str = "zenith_color_primary";
/// Wszystko, co zmienia ten panel i okno wyboru koloru.
pub const KEYS: [&str; 3] = [SOURCE, PRIMARY, "zenith_color_secondary"];

const MINE: &str = "zenith_my_themes";
const MAX_MINE: usize = 60;

thread_local! {
    // nazwa nowego motywu albo wklejony tekst cudzego
    static DRAFT: RefCell<String> = RefCell::default();
    // motywy ze sklepu; None, zanim ktoś otworzy panel „Kolory”
    static LOOKS: RefCell<Option<Vec<Look>>> = const { RefCell::new(None) };
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn key(primary: bool) -> &'static str {
    if primary {
        PRIMARY
    } else {
        KEYS[2]
    }
}

fn row(id: &str) -> SetRow {
    SetRow {
        id: format!("colors:{id}").into(),
        sub: 1,
        ..SetRow::default()
    }
}

/// Własny kolor; None, gdy go nie wybrano albo zastępuje go gotowy motyw lub system.
pub fn own(primary: bool) -> Option<String> {
    prefs::value(key(primary)).filter(|_| crate::appearance::given_color(primary).is_none())
}

/// Kolor widoczny bez własnego: z gotowego motywu, z systemu albo domyślny stylu.
fn without_own(primary: bool) -> String {
    crate::appearance::given_color(primary).unwrap_or_else(|| crate::appearance::default_color(primary))
}

fn now(primary: bool) -> slint::Color {
    let code = own(primary).and_then(|v| hex(&v)).unwrap_or_else(|| without_own(primary));
    crate::pick::color_of(&code).unwrap_or_default()
}

/// Zmieniony kolor robi z gotowego motywu własny; drugi zostaje taki, jaki było widać.
pub fn take_over(primary: bool) {
    if crate::appearance::given_color(primary).is_none() {
        return;
    }
    if let Some(c) = crate::appearance::given_color(!primary) {
        prefs::put(key(!primary), &c);
    }
    prefs::put(SOURCE, "own");
}

fn head() -> SetRow {
    SetRow {
        kind: 3,
        name: tr("colorSource").into(),
        desc: tr("colorSourceDesc").into(),
        button: tr("settingsRestore").into(),
        disabled: crate::appearance::source() == "own" && own(true).is_none() && own(false).is_none(),
        first: true,
        ..row("head")
    }
}

fn source_row() -> SetRow {
    SetRow {
        kind: 10,
        tiles: ModelRc::new(VecModel::from(crate::appearance::color_tiles())),
        ..row("source")
    }
}

fn color_row(primary: bool) -> SetRow {
    let saved = own(primary).unwrap_or_default();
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
        button: without_own(primary).into(),
        button_2: if saved.is_empty() { String::new() } else { tr("colorDefault") }.into(),
        ..row(if primary { "primary" } else { "secondary" })
    }
}

fn good(l: &Look) -> bool {
    [&l.primary, &l.secondary].iter().all(|c| hex(c).as_ref() == Some(c))
}

fn mine() -> Vec<Look> {
    prefs::value(MINE).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
}

/// Bieżący wygląd pod podaną nazwą.
fn current(name: &str) -> Look {
    let color = |primary| {
        let c = now(primary).to_argb_u8();
        format!("#{:02x}{:02x}{:02x}", c.red, c.green, c.blue)
    };
    Look {
        name: name.into(),
        skin: prefs::value("zenith_skin").unwrap_or_default(),
        light: crate::appearance::is_light(),
        primary: color(true),
        secondary: color(false),
    }
}

/// Tekst motywu od kogoś innego; sama nazwa to None.
fn pasted(text: &str) -> Option<Look> {
    let mut l: Look = serde_json::from_str(text.trim()).ok()?;
    l.name = l.name.trim().chars().take(40).collect();
    let known = l.skin.is_empty() || crate::settings::SKINS.iter().any(|s| s.0 == l.skin);
    (good(&l) && known && !l.name.is_empty()).then_some(l)
}

fn keep(l: Look) {
    let mut all = mine();
    all.retain(|m| m.name != l.name);
    all.insert(0, l);
    all.truncate(MAX_MINE);
    prefs::put(MINE, &serde_json::to_string(&all).unwrap_or_default());
}

fn wear(l: &Look) {
    prefs::put(SOURCE, "own");
    prefs::put(PRIMARY, &l.primary);
    prefs::put(key(false), &l.secondary);
    crate::settings::pick_value("theme", if l.light { "light" } else { "dark" });
    crate::settings::pick_value("skin", if l.skin.is_empty() { "zenith" } else { &l.skin });
}

fn tile(l: &Look) -> SetTile {
    let color = |c: &str| crate::pick::color_of(c).unwrap_or_default();
    SetTile {
        name: l.name.as_str().into(),
        a: color(if l.light { "#ffffff" } else { "#0b0d14" }),
        b: color(&l.primary),
        c: color(&l.secondary),
        swatch: true,
        on: shown(l),
        ..Default::default()
    }
}

fn mine_rows() -> Vec<SetRow> {
    let all = mine();
    let mut rows = vec![SetRow {
        kind: 5,
        wide: true,
        name: tr("myThemes").into(),
        desc: tr("myThemesDesc").into(),
        value: DRAFT.with(|d| d.borrow().as_str().into()),
        button: tr("myThemesField").into(),
        button_2: tr("libSave").into(),
        ..row("mine")
    }];
    if !all.is_empty() {
        let tiles: Vec<SetTile> = all.iter().map(tile).collect();
        rows.push(SetRow {
            kind: 10,
            tiles: ModelRc::new(VecModel::from(tiles)),
            ..row("mine-tiles")
        });
    }
    if let Some(l) = all.iter().find(|l| shown(l)) {
        rows.push(SetRow {
            kind: 3,
            name: l.name.as_str().into(),
            button: tr("myThemesCopy").into(),
            button_2: tr("userPluginRemove").into(),
            ..row("mine-worn")
        });
    }
    rows
}

fn shown(l: &Look) -> bool {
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
            let Ok(Some(f)) = zp::store::file().await else {
                // bez sieci: następne wejście do Kolorów pyta znowu
                let _ = slint::invoke_from_event_loop(|| LOOKS.with(|l| *l.borrow_mut() = None));
                return;
            };
            let all = f.themes.into_iter().filter(good).collect();
            let _ = slint::invoke_from_event_loop(move || {
                LOOKS.with(|l| *l.borrow_mut() = Some(all));
                crate::settings::refresh();
            });
        });
        return Vec::new();
    };
    all.iter().map(tile).collect()
}

pub fn rows() -> Vec<SetRow> {
    let mut rows = vec![head(), color_row(true), color_row(false), source_row()];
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
    rows.extend(mine_rows());
    if let Some(r) = rows.last_mut() {
        r.last = true;
    }
    rows
}

pub fn item(id: &str, i: usize) -> bool {
    if id == "colors:looks" {
        if let Some(l) = LOOKS.with(|l| l.borrow().as_ref()?.get(i).cloned()) {
            wear(&l);
        }
        return true;
    }
    if id == "colors:mine-tiles" {
        if let Some(l) = mine().get(i) {
            wear(l);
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
        "colors:mine" => {
            DRAFT.with(|d| *d.borrow_mut() = value.chars().take(400).collect());
            return true;
        }
        _ => return false,
    };
    if let Some(h) = hex(value) {
        take_over(primary);
        prefs::put(key(primary), &h);
        crate::appearance::repaint();
        crate::settings::patch(id, |r| r.swatch = now(primary));
        let other = if primary { "colors:secondary" } else { "colors:primary" };
        crate::settings::patch(other, |r| *r = color_row(!primary));
        crate::settings::patch("colors:source", |r| *r = source_row());
        crate::settings::patch("colors:head", |r| *r = head());
    }
    true
}

/// „Domyślny” przy polu koloru albo próbka.
pub fn press(id: &str, which: i32) -> bool {
    let worn = || mine().into_iter().find(shown);
    let primary = match id {
        "colors:mine" => {
            let text = DRAFT.take();
            let name: String = text.trim().chars().take(40).collect();
            match pasted(&text) {
                Some(l) => {
                    wear(&l);
                    keep(l);
                }
                None if name.is_empty() => {}
                None => {
                    let l = current(&name);
                    wear(&l);
                    keep(l);
                }
            }
            return true;
        }
        "colors:mine-worn" => {
            if let Some(l) = worn() {
                if which == 2 {
                    let left: Vec<Look> = mine().into_iter().filter(|m| m.name != l.name).collect();
                    prefs::put(MINE, &serde_json::to_string(&left).unwrap_or_default());
                } else {
                    crate::settings::copy(&serde_json::to_string(&l).unwrap_or_default(), "shareCardCopied");
                }
            }
            return true;
        }
        "colors:head" => {
            KEYS.iter().for_each(|k| prefs::clear(k));
            crate::appearance::repaint();
            return true;
        }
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
