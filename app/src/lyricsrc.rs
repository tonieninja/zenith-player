// Panel „Źródła tekstu” jak LyricsSourcesSettings.tsx: kolejność, główne źródło, wyłączanie i podmiana na lepsze.
use crate::ui::SetRow;
use zenith_player_lib::{self as zp, prefs};

const KEY: &str = "zenith_lyrics_sources";
const UPGRADE: &str = "zenith_lyrics_upgrade";

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn save(order: &[String], off: &[String]) {
    prefs::put(KEY, &serde_json::json!({ "order": order, "off": off }).to_string());
    with_lyrics_reload();
}

// tekst grającego utworu pobiera się od nowa, bo klucz pamięci zależy od źródeł
fn with_lyrics_reload() {
    crate::lyricsview::sources_changed();
}

pub fn rows() -> Vec<SetRow> {
    let (order, on) = zp::lyrics::source_order();
    let n = order.len() as i32;
    let mut rows: Vec<SetRow> = order
        .iter()
        .enumerate()
        .map(|(i, id)| SetRow {
            id: format!("lyrics-sources:src={id}").into(),
            sub: 1,
            kind: 9,
            value: id.as_str().into(),
            step: i as i32,
            steps: n,
            on: on.contains(id),
            primary: i == 0,
            button: if i == 0 {
                tr("lyricsSourceTop")
            } else {
                tr("lyricsSourceMakeTop").replace("{name}", id)
            }
            .into(),
            button_2: format!("{}: {id}", tr("lyricsSourceUp")).into(),
            desc: format!("{}: {id}", tr("lyricsSourceDown")).into(),
            first: i == 0,
            ..SetRow::default()
        })
        .collect();
    rows.push(SetRow {
        id: "lyrics-sources:upgrade".into(),
        sub: 1,
        kind: 1,
        on: crate::sound::flag(UPGRADE, true),
        name: tr("lyricsUpgrade").into(),
        desc: tr("lyricsUpgradeDesc").into(),
        ..SetRow::default()
    });
    rows.push(SetRow {
        id: "lyrics-sources:reset".into(),
        sub: 1,
        kind: 3,
        button: tr("lyricsSourcesReset").into(),
        last: true,
        ..SetRow::default()
    });
    rows
}

/// Gwiazdka (1) robi źródło głównym, strzałki (2, 3) przesuwają o jedno miejsce; moveSource.
pub fn press(id: &str, which: i32) -> bool {
    if id == "lyrics-sources:reset" {
        prefs::clear(KEY);
        prefs::put(UPGRADE, "1");
        with_lyrics_reload();
        return true;
    }
    let Some(src) = id.strip_prefix("lyrics-sources:src=") else {
        return false;
    };
    let (mut order, on) = zp::lyrics::source_order();
    let off: Vec<String> = order.iter().filter(|x| !on.contains(x)).cloned().collect();
    let Some(from) = order.iter().position(|x| x == src) else {
        return true;
    };
    let to = match which {
        1 => 0,
        2 => from.saturating_sub(1),
        _ => (from + 1).min(order.len() - 1),
    };
    if to != from {
        let x = order.remove(from);
        order.insert(to, x);
        save(&order, &off);
    }
    true
}

pub fn toggle(id: &str) -> bool {
    if id == "lyrics-sources:upgrade" {
        let on = crate::sound::flag(UPGRADE, true);
        prefs::put(UPGRADE, if on { "0" } else { "1" });
        with_lyrics_reload();
        return true;
    }
    let Some(src) = id.strip_prefix("lyrics-sources:src=") else {
        return false;
    };
    let (order, on) = zp::lyrics::source_order();
    let mut off: Vec<String> = order.iter().filter(|x| !on.contains(x)).cloned().collect();
    if let Some(i) = off.iter().position(|x| x == src) {
        off.remove(i);
    } else {
        off.push(src.to_string());
    }
    save(&order, &off);
    true
}
