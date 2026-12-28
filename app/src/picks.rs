// Kafelki z podglądem (ui/picks.slint): kroki „Wygląd” i „Dźwięk” powitania oraz początek Ustawień w układzie 3.
use crate::appearance::{color_tiles, tile_source, tokens_with};
use crate::settings;
use crate::theme::Tokens;
use crate::ui::{PickLook, PickOpt, PickSet};
use slint::{Model, ModelRc, VecModel};
use zenith_player_lib::{self as zp, prefs};

pub const LOOK: [&str; 4] = ["theme", "skin", "colors", "player-layout"];
pub const SOUND: [&str; 3] = ["audio-quality", "loudness", "transitions"];
/// Wartości z dopiskiem „Polecane”.
const BEST: [(&str, &str); 7] = [
    ("theme", "dark"),
    ("skin", "zenith"),
    ("colors", "own"),
    ("player-layout", "classic"),
    ("audio-quality", "auto"),
    ("loudness", "normal"),
    ("transitions", "gapless"),
];
const NORM: &str = "loudness-normalization";
const NORM_LEVEL: &str = "zenith_norm_level";
const GAPLESS: &str = "zenith_gapless_albums";
const AUTOMIX: &str = "zenith_automix";

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn look(skin: crate::skin::Skin, t: &Tokens) -> PickLook {
    PickLook {
        kind: skin.look().into(),
        dark: t.dark,
        bg: t.bg.to_slint(),
        bar: t.bar.to_slint(),
        ink: t.text_strong.to_slint(),
        accent: t.accent_1.to_slint(),
        primary: t.primary.to_slint(),
    }
}

/// Theme.round skórki.
fn round(skin: &str) -> f32 {
    match skin {
        "coral" => 0.75,
        "fjord" => 0.5,
        "brut" => 0.4,
        "hifi" => 0.3,
        "glass" => 1.2,
        "mochi" => 1.4,
        "pixel" | "mono" | "blueprint" => 0.0,
        _ => 1.0,
    }
}

fn loudness() -> &'static str {
    let level = prefs::value(NORM_LEVEL).unwrap_or_default();
    match level.as_str() {
        _ if !settings::plugin_on(NORM) => "off",
        "quiet" => "quiet",
        "loud" => "loud",
        _ => "normal",
    }
}

fn transitions() -> &'static str {
    let on = |key, default| crate::sound::flag(key, default);
    match settings::plugin_on("crossfade") {
        true if on(AUTOMIX, false) => "automix",
        true => "crossfade",
        false if on(GAPLESS, true) => "gapless",
        false => "off",
    }
}

fn set(id: &str) -> Option<PickSet> {
    let own = |list: &[(&str, &str)], now: &str| {
        (list.iter().map(|(v, l)| (v.to_string(), tr(l))).collect::<Vec<_>>(), now.to_string())
    };
    let (title, note, shape, (values, now)) = match id {
        "theme" => ("theme", "", "window", settings::select_of(id)?),
        "skin" => ("skin", "", "window", settings::select_of(id)?),
        "colors" => {
            let tiles = color_tiles();
            let now = tiles.iter().position(|t| t.on).and_then(tile_source).unwrap_or("own");
            let ids = (0..).map_while(tile_source).map(str::to_string);
            ("colors", "", "dot", (ids.zip(tiles.into_iter().map(|t| t.name.into())).collect(), now.into()))
        }
        "player-layout" => ("playerLayout", "", "layout", settings::select_of(id)?),
        "audio-quality" => ("audioQuality", "audioQualityDesc", "text", settings::select_of(id)?),
        "loudness" => {
            let list = [("off", "glassOff"), ("quiet", "normQuiet"), ("normal", "normNormal"), ("loud", "normLoud")];
            let note = if loudness() == "loud" { "normLoudDesc" } else { "pluginDesc_loudness-normalization" };
            ("pluginName_loudness-normalization", note, "text", own(&list, loudness()))
        }
        "transitions" => {
            let list = [
                ("gapless", "gaplessAlbums"),
                ("crossfade", "pluginName_crossfade"),
                ("automix", "automix"),
                ("off", "glassOff"),
            ];
            let note = match transitions() {
                "gapless" => "gaplessAlbumsDesc",
                "crossfade" => "pluginDesc_crossfade",
                "automix" => "automixDesc",
                _ => "",
            };
            ("settingsCard_between", note, "text", own(&list, transitions()))
        }
        _ => return None,
    };
    let best = BEST.iter().find(|b| b.0 == id).map_or("", |b| b.1);
    let light = crate::appearance::is_light();
    let skin = crate::skin::read();
    let src = prefs::value("zenith_color_source").unwrap_or_default();
    let opts: Vec<PickOpt> = values
        .into_iter()
        .map(|(v, name)| {
            let mut o = PickOpt {
                name: name.into(),
                on: v == now,
                best: v == best,
                round: round(if id == "skin" { &v } else { skin.name() }),
                ..Default::default()
            };
            match id {
                "theme" => {
                    o.look = look(skin, &tokens_with(skin, v == "light", &src));
                    o.half = v == "system";
                    o.look_2 = look(skin, &tokens_with(skin, true, &src));
                }
                "skin" => {
                    let of = crate::skin::of(Some(&v));
                    o.look = look(of, &tokens_with(of, light, &src));
                }
                // okładka i system nie mają własnych barw, więc zamiast próbki dostają ikonę
                "colors" if v != "cover" && v != "system" => {
                    let t = tokens_with(skin, light, &v);
                    let tile = color_tiles().into_iter().find(|t| t.swatch && t.name == o.name);
                    o.look = tile.map_or(look(skin, &t), |c| PickLook { bar: c.a, primary: c.b, accent: c.c, ..look(skin, &t) });
                    // bez własnych kolorów „własne” to zwykły Zenith
                    if v == "own" && prefs::value(crate::colors::PRIMARY).is_none() {
                        o.name = tr("colorDefault").into();
                    }
                }
                _ => {}
            }
            o.id = v.into();
            o
        })
        .collect();
    Some(PickSet {
        id: id.into(),
        title: tr(title).into(),
        note: if note.is_empty() { String::new() } else { tr(note) }.into(),
        shape: shape.into(),
        opts: ModelRc::new(VecModel::from(opts)),
    })
}

/// Zestawy `ids` do modelu z ekranu; te same kafelki zostają na miejscu, żeby nie gubić fokusu.
pub fn show(live: &ModelRc<PickSet>, ids: &[&str], put: impl FnOnce(ModelRc<PickSet>)) {
    let new: Vec<PickSet> = ids.iter().filter_map(|id| set(id)).collect();
    if live.row_count() != new.len() || !live.iter().zip(&new).all(|(a, b)| a.id == b.id) {
        return put(ModelRc::new(VecModel::from(new)));
    }
    for (i, mut set) in new.into_iter().enumerate() {
        let Some(was) = live.row_data(i) else { continue };
        settings::reuse(&was.opts, &mut set.opts);
        if was != set {
            live.set_row_data(i, set);
        }
    }
}

/// Wybór idzie tą samą drogą co w Ustawieniach.
pub fn pick(id: &str, v: &str) {
    match id {
        "colors" => {
            if let Some(i) = (0..).map_while(tile_source).position(|s| s == v) {
                settings::item("colors:source", i);
            }
        }
        "loudness" => {
            settings::set_plugin_on(NORM, v != "off");
            if v != "off" {
                prefs::put(NORM_LEVEL, v);
            }
            settings::applied(NORM);
        }
        "transitions" => {
            let blend = v == "crossfade" || v == "automix";
            settings::set_plugin_on("crossfade", blend);
            // przy przenikaniu albumy bez przerw zostają takie, jak były
            if blend {
                prefs::put(AUTOMIX, if v == "automix" { "1" } else { "0" });
            } else {
                prefs::put(GAPLESS, if v == "gapless" { "1" } else { "0" });
            }
            settings::applied("crossfade");
        }
        _ => return settings::choose(id, v),
    }
    settings::refresh();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_set_marks_one_recommended_choice() {
        for id in LOOK.iter().chain(&SOUND) {
            let set = set(id).unwrap();
            assert_eq!(set.opts.iter().filter(|o| o.best).count(), 1, "{id}");
            assert_eq!(set.opts.iter().filter(|o| o.on).count(), 1, "{id}");
        }
    }
}
