// Opcje pod rozwiniętym wierszem wtyczki jak PLUGIN_OPTIONS: suwaki, przełączniki, listy i pola zapisane w prefs.
use crate::ui::SetRow;
use zenith_player_lib::{self as zp, prefs};

#[derive(Clone, Copy)]
enum Unit {
    Secs,
    Ms,
    Pct,
}

#[derive(Clone, Copy)]
enum Opt {
    Range {
        key: &'static str,
        min: f64,
        max: f64,
        step: f64,
        default: f64,
        unit: Unit,
    },
    Flag {
        key: &'static str,
        default: bool,
    },
    /// Zapisane jest ukrycie, więc przełącznik pokazuje odwrotność (FlagRow `inverted`).
    Hide {
        key: &'static str,
    },
    Select {
        key: &'static str,
        values: &'static [(&'static str, &'static str)],
        default: &'static str,
    },
    Text {
        key: &'static str,
        placeholder: &'static str,
    },
    /// Sam akapit (.plugin-desc w panelu).
    Note,
    /// Przycisk przechodzący do widoku (np. lista pobranych w Bibliotece).
    Go {
        label: &'static str,
        view: &'static str,
    },
}

struct Spec {
    /// Opcja widoczna tylko przy danej wartości flagi (klucz, domyślna, wymagana), np. tekst w pliku tylko z tagami.
    when: Option<(&'static str, bool, bool)>,
    entry: &'static str,
    id: &'static str,
    name: &'static str,
    desc: &'static str,
    opt: Opt,
}

const NORM_LEVELS: &[(&str, &str)] = &[
    ("quiet", "normQuiet"),
    ("normal", "normNormal"),
    ("loud", "normLoud"),
];
const DISCORD_LISTS: &[(&str, &str)] = &[
    ("song", "npTitle"),
    ("artist", "typeArtist"),
    ("app", "Zenith"),
];
// shortcut: „Graj miks” przy liście i ostrzeżenie o zbliżaniu się do limitu czekają na listę pobranych w ustawieniach
const MIX_SIZES: &[(&str, &str)] = &[
    ("0", "reverbOff"),
    ("25", "dlMixSongs"),
    ("50", "dlMixSongs"),
    ("100", "dlMixSongs"),
];
const LIMITS_GB: &[(&str, &str)] = &[
    ("0", "dlLimitNone"),
    ("1", "1 GB"),
    ("2", "2 GB"),
    ("5", "5 GB"),
    ("10", "10 GB"),
    ("20", "20 GB"),
    ("50", "50 GB"),
];
const DEPTHS: &[(&str, &str)] = &[("1", "1"), ("2", "2"), ("3", "3")];
const QUEUE_STARTS: &[(&str, &str)] = &[
    ("last", "queueStartLast"),
    ("play", "queueStartPlay"),
    ("pause", "queueStartPause"),
];
const OVERLAY_SIZES: &[(&str, &str)] = &[
    ("auto", "overlaySizeAuto"),
    ("sm", "overlaySizeSm"),
    ("md", "overlaySizeMd"),
    ("lg", "overlaySizeLg"),
    ("xl", "overlaySizeXl"),
];
const OVERLAY_ALIGNS: &[(&str, &str)] = &[
    ("bottom", "overlayPosBottom"),
    ("center", "overlayPosCenter"),
    ("top", "overlayPosTop"),
];
const QUEUE: Option<(&str, bool, bool)> = Some(("zenith_remember_queue", true, true));

#[rustfmt::skip]
const SPECS: &[Spec] = &[
    Spec { when: None, entry: "remember-session", id: "queue", name: "rememberQueue", desc: "rememberQueueDesc",
        opt: Opt::Flag { key: "zenith_remember_queue", default: true } },
    Spec { when: QUEUE, entry: "remember-session", id: "start", name: "queueStart", desc: "queueStartDesc",
        opt: Opt::Select { key: "zenith_queue_start", values: QUEUE_STARTS, default: "last" } },
    Spec { when: QUEUE, entry: "remember-session", id: "shuffle", name: "rememberShuffle", desc: "",
        opt: Opt::Flag { key: "zenith_remember_shuffle", default: true } },
    Spec { when: None, entry: "remember-session", id: "loop", name: "rememberLoop", desc: "",
        opt: Opt::Flag { key: "zenith_remember_loop", default: true } },
    Spec { when: None, entry: "remember-session", id: "volume", name: "rememberVolume", desc: "",
        opt: Opt::Flag { key: REMEMBER_VOLUME, default: true } },
    Spec { when: Some((REMEMBER_VOLUME, true, false)), entry: "remember-session", id: "fixed", name: "fixedVolumeLevel", desc: "",
        opt: Opt::Range { key: "zenith_volume_fixed", min: 0.0, max: 1.0, step: 0.01, default: 0.5, unit: Unit::Pct } },
    Spec { when: None, entry: "remember-session", id: "muted", name: "rememberMuted", desc: "",
        opt: Opt::Flag { key: "zenith_remember_muted", default: false } },
    Spec { when: None, entry: "remember-session", id: "remaining", name: "rememberRemaining", desc: "",
        opt: Opt::Flag { key: "zenith_remember_remaining", default: true } },
    Spec { when: None, entry: "crossfade", id: "secs", name: "crossfadeDuration", desc: "crossfadeDurationDesc",
        opt: Opt::Range { key: "zenith_crossfade_secs", min: 2.0, max: 12.0, step: 1.0, default: 6.0, unit: Unit::Secs } },
    Spec { when: None, entry: "crossfade", id: "automix", name: "automix", desc: "automixDesc",
        opt: Opt::Flag { key: "zenith_automix", default: false } },
    Spec { when: None, entry: "fade-on-pause", id: "ms", name: "fadePauseMs", desc: "fadePauseDesc",
        opt: Opt::Range { key: "zenith_fade_pause_ms", min: 0.0, max: 600.0, step: 20.0, default: 280.0, unit: Unit::Ms } },
    Spec { when: None, entry: "preload-next", id: "depth", name: "preloadDepth", desc: "preloadDepthDesc",
        opt: Opt::Select { key: "zenith_preload_depth", values: DEPTHS, default: "2" } },
    Spec { when: None, entry: "loudness-normalization", id: "level", name: "normLevel", desc: "",
        opt: Opt::Select { key: "zenith_norm_level", values: NORM_LEVELS, default: "normal" } },
    Spec { when: None, entry: "loudness-normalization", id: "hint", name: "", desc: "loudnessHint", opt: Opt::Note },
    Spec { when: None, entry: "lyrics-overlay", id: "contrast", name: "highContrastLyrics", desc: "highContrastLyricsDesc",
        opt: Opt::Flag { key: "zenith_lyrics_high_contrast", default: true } },
    Spec { when: None, entry: "lyrics-overlay", id: "font", name: "overlayFontSize", desc: "overlayFontSizeDesc",
        opt: Opt::Select { key: "zenith_overlay_font", values: OVERLAY_SIZES, default: "auto" } },
    Spec { when: None, entry: "lyrics-overlay", id: "align", name: "overlayPosition", desc: "overlayPositionDesc",
        opt: Opt::Select { key: "zenith_overlay_align", values: OVERLAY_ALIGNS, default: "bottom" } },
    Spec { when: None, entry: "lyrics-overlay", id: "opacity", name: "overlayOpacity", desc: "overlayOpacityDesc",
        opt: Opt::Range { key: "zenith_overlay_opacity", min: 0.45, max: 0.95, step: 0.01, default: 0.88, unit: Unit::Pct } },
    Spec { when: None, entry: "lyrics-overlay", id: "meta", name: "overlayHideMeta", desc: "overlayHideMetaDesc",
        opt: Opt::Flag { key: "zenith_overlay_hide_meta", default: false } },
    Spec { when: None, entry: "mini-player", id: "card", name: "miniCard", desc: "miniCardDesc",
        opt: Opt::Flag { key: "zenith_mini_card", default: false } },
    Spec { when: None, entry: "mini-player", id: "lyrics", name: "miniLyrics", desc: "miniLyricsDesc",
        opt: Opt::Flag { key: "zenith_mini_lyrics", default: false } },
    Spec { when: None, entry: "mini-player", id: "play", name: "miniShowPlay", desc: "", opt: Opt::Hide { key: "zenith_mini_hide_play" } },
    Spec { when: None, entry: "mini-player", id: "seek", name: "miniShowSeek", desc: "", opt: Opt::Hide { key: "zenith_mini_hide_seek" } },
    Spec { when: None, entry: "mini-player", id: "like", name: "miniShowLike", desc: "", opt: Opt::Hide { key: "zenith_mini_hide_like" } },
    Spec { when: None, entry: "mini-player", id: "prev", name: "miniShowPrev", desc: "", opt: Opt::Hide { key: "zenith_mini_hide_prev" } },
    Spec { when: None, entry: "mini-player", id: "next", name: "miniShowNext", desc: "", opt: Opt::Hide { key: "zenith_mini_hide_next" } },
    Spec { when: None, entry: "mini-player", id: "volume", name: "miniShowVolume", desc: "", opt: Opt::Hide { key: "zenith_mini_hide_volume" } },
    Spec { when: None, entry: "second-screen-lyrics", id: "meta", name: "secondScreenHideMeta", desc: "secondScreenHideMetaDesc",
        opt: Opt::Flag { key: "zenith_second_hide_meta", default: false } },
    Spec { when: None, entry: "webhook", id: "url", name: "webhookUrl", desc: "webhookUrlDesc",
        opt: Opt::Text { key: "zenith_webhook_url", placeholder: "https://discord.com/api/webhooks/..." } },
    Spec { when: None, entry: "duck-on-voice", id: "level", name: "duckLevel", desc: "duckLevelDesc",
        opt: Opt::Range { key: "zenith_duck_level", min: 0.05, max: 0.5, step: 0.05, default: 0.2, unit: Unit::Pct } },
    Spec { when: None, entry: "duck-on-voice", id: "sens", name: "duckSensitivity", desc: "duckSensitivityDesc",
        opt: Opt::Range { key: "zenith_duck_sensitivity", min: 0.01, max: 0.12, step: 0.01, default: 0.04, unit: Unit::Pct } },
    Spec { when: None, entry: "discord-rpc", id: "list", name: "discordList", desc: "discordListDesc",
        opt: Opt::Select { key: "zenith_discord_list", values: DISCORD_LISTS, default: "song" } },
    Spec { when: None, entry: "discord-rpc", id: "paused", name: "discordOnPause", desc: "",
        opt: Opt::Flag { key: "zenith_discord_paused", default: true } },
    Spec { when: None, entry: "discord-rpc", id: "buttons", name: "discordButtons", desc: "discordButtonsDesc",
        opt: Opt::Flag { key: "zenith_discord_buttons", default: true } },
    Spec { when: None, entry: "discord-rpc", id: "app", name: "discordAppId", desc: "discordAppIdDesc",
        opt: Opt::Text { key: "zenith_discord_client_id", placeholder: "1514342633374486709" } },
    Spec { when: None, entry: "downloads", id: "hint", name: "", desc: "dlHint", opt: Opt::Note },
    Spec { when: None, entry: "downloads", id: "tags", name: "dlTags", desc: "dlTagsDesc",
        opt: Opt::Flag { key: "zenith_download_tags", default: false } },
    Spec { when: Some(("zenith_download_tags", false, true)), entry: "downloads", id: "lyrics", name: "dlLyrics", desc: "dlLyricsDesc",
        opt: Opt::Flag { key: "zenith_download_lyrics", default: true } },
    Spec { when: None, entry: "downloads", id: "liked", name: "dlLiked", desc: "dlLikedDesc",
        opt: Opt::Flag { key: "zenith_dl_liked", default: false } },
    Spec { when: None, entry: "downloads", id: "mix", name: "dlMix", desc: "dlMixDesc",
        opt: Opt::Select { key: "zenith_dl_mix", values: MIX_SIZES, default: "0" } },
    Spec { when: None, entry: "downloads", id: "limit", name: "dlLimit", desc: "",
        opt: Opt::Select { key: "zenith_download_limit_gb", values: LIMITS_GB, default: "0" } },
    Spec { when: None, entry: "downloads", id: "list", name: "", desc: "", opt: Opt::Go { label: "openDownloads", view: "downloads" } },
    Spec { when: None, entry: "skip-ai-music", id: "note", name: "", desc: "aiListNote", opt: Opt::Note },
    Spec { when: None, entry: "dualsense-pad", id: "hint", name: "", desc: "dualSenseHint", opt: Opt::Note },
];

/// Bez uzupełnienia tych opcji samo włączenie nic nie daje, więc wiersz rozwija się od razu (NEEDS_SETUP).
pub const NEEDS_SETUP: &[&str] = &[
    "webhook",
    "block-artists",
    "lastfm-scrobbler",
    "listenbrainz-scrobbler",
    "remote-control",
    "listening-room",
];

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn spec(id: &str) -> Option<&'static Spec> {
    let (entry, opt) = id.split_once(':')?;
    SPECS.iter().find(|s| s.entry == entry && s.id == opt)
}

pub fn has(entry: &str) -> bool {
    SPECS.iter().any(|s| s.entry == entry)
}

fn number(key: &str, min: f64, max: f64, default: f64) -> f64 {
    prefs::value(key)
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| (min..=max).contains(v))
        .unwrap_or(default)
}

const REMEMBER_VOLUME: &str = "zenith_remember_volume";

pub fn flag(key: &str, default: bool) -> bool {
    // rememberVolume: bez zapisu liczy się stara stała głośność z zenith_volume_fixed_on
    let default = if key == REMEMBER_VOLUME {
        prefs::value("zenith_volume_fixed_on").as_deref() != Some("1")
    } else {
        default
    };
    prefs::value(key).map_or(default, |v| v == "1")
}

fn chosen(key: &str, values: &[(&str, &str)], default: &'static str) -> String {
    prefs::value(key)
        .filter(|v| values.iter().any(|o| o.0 == v))
        .unwrap_or(default.into())
}

/// Podpis opcji: dosłowny („1 GB”, „Zenith”) albo z tłumaczeń, z wartością w miejscu {n}.
fn label(v: &str, l: &str) -> String {
    if l.chars()
        .next()
        .is_some_and(|c| c.is_uppercase() || c.is_ascii_digit())
    {
        l.to_string()
    } else {
        tr(l).replace("{n}", v)
    }
}

fn shown(v: f64, unit: Unit) -> String {
    match unit {
        Unit::Secs => format!("{v} s"),
        Unit::Ms => format!("{v} ms"),
        Unit::Pct => format!("{}%", (v * 100.0).round()),
    }
}

/// Wiersze panelu; pierwszy i ostatni domykają tło `.setting-options`.
pub fn rows(entry: &str) -> Vec<SetRow> {
    let specs: Vec<&Spec> = SPECS
        .iter()
        .filter(|s| s.entry == entry && s.when.is_none_or(|(k, d, want)| flag(k, d) == want))
        .collect();
    let n = specs.len();
    specs
        .into_iter()
        .enumerate()
        .map(|(i, s)| {
            let mut r = SetRow {
                id: format!("{}:{}", s.entry, s.id).into(),
                name: if s.name.is_empty() {
                    String::new()
                } else {
                    tr(s.name)
                }
                .into(),
                desc: if s.desc.is_empty() {
                    String::new()
                } else {
                    tr(s.desc)
                }
                .into(),
                sub: 1,
                first: i == 0,
                last: i + 1 == n,
                ..SetRow::default()
            };
            match s.opt {
                Opt::Range {
                    key,
                    min,
                    max,
                    step,
                    default,
                    unit,
                } => {
                    let v = number(key, min, max, default);
                    r.kind = 4;
                    r.steps = ((max - min) / step).round() as i32 + 1;
                    r.step = ((v - min) / step).round() as i32;
                    r.value = shown(v, unit).into();
                }
                Opt::Flag { key, default } => {
                    r.kind = 1;
                    r.on = flag(key, default);
                }
                Opt::Hide { key } => {
                    r.kind = 1;
                    r.on = !flag(key, false);
                }
                Opt::Select {
                    key,
                    values,
                    default,
                } => {
                    let cur = chosen(key, values, default);
                    r.kind = 2;
                    r.value = values
                        .iter()
                        .find(|o| o.0 == cur)
                        .map(|o| label(o.0, o.1))
                        .unwrap_or_default()
                        .into();
                    // normLoudDesc tylko przy „Głośno”, bo tylko ten poziom podbija ciche nagrania
                    if s.entry == "loudness-normalization" && cur == "loud" {
                        r.desc = tr("normLoudDesc").into();
                    }
                }
                Opt::Text { key, placeholder } => {
                    r.kind = 5;
                    r.value = prefs::value(key).unwrap_or_default().into();
                    r.button = placeholder.into();
                }
                // aiListCount i podpis źródeł listy: CC BY 4.0 wymaga uznania autorstwa
                Opt::Note if s.entry == "skip-ai-music" => {
                    let n = zp::filters::ai_list_size();
                    let count = if n > 0 {
                        tr("aiListCount").replace("{n}", &n.to_string())
                    } else {
                        tr("aiListPending")
                    };
                    r.desc = format!(
                        "{count}\n{}\n{} Soul Over AI (CC BY 4.0) {} Spotify AI Blocker (CennoxX, MIT), {} Flow AI list.",
                        tr("aiListNote"),
                        tr("aiListCredit"),
                        tr("aiListAnd"),
                        tr("aiListVia")
                    )
                    .into();
                }
                Opt::Note => {}
                Opt::Go { label, .. } => {
                    r.kind = 3;
                    r.button = tr(label).into();
                }
            }
            r
        })
        .collect()
}

/// Opcje listy (wartość, podpis) i wybrana wartość.
pub fn select_of(id: &str) -> Option<(Vec<(String, String)>, String)> {
    let Opt::Select {
        key,
        values,
        default,
    } = spec(id)?.opt
    else {
        return None;
    };
    let opts = values
        .iter()
        .map(|(v, l)| (v.to_string(), label(v, l)))
        .collect();
    Some((opts, chosen(key, values, default)))
}

/// Zwraca wpis, którego dotyczyła zmiana, żeby ustawienia mogły ją przekazać dalej.
pub fn toggle(id: &str) -> Option<&'static str> {
    let s = spec(id)?;
    let (key, default) = match s.opt {
        Opt::Flag { key, default } => (key, default),
        Opt::Hide { key } => (key, false),
        _ => return None,
    };
    prefs::put(key, if flag(key, default) { "0" } else { "1" });
    Some(s.entry)
}

pub fn choose(id: &str, value: &str) -> Option<&'static str> {
    let s = spec(id)?;
    let Opt::Select { key, values, .. } = s.opt else {
        return None;
    };
    values
        .iter()
        .any(|o| o.0 == value)
        .then(|| prefs::put(key, value))?;
    Some(s.entry)
}

pub fn range(id: &str, i: i32) -> Option<&'static str> {
    let s = spec(id)?;
    let Opt::Range {
        key,
        min,
        max,
        step,
        ..
    } = s.opt
    else {
        return None;
    };
    // setki: 0,05 + 3 × 0,05 w f64 to 0,2000…04, a zapis ma wyglądać jak z suwaka przeglądarki
    let v = ((min + f64::from(i) * step).clamp(min, max) * 100.0).round() / 100.0;
    prefs::put(key, &v.to_string());
    Some(s.entry)
}

/// Widok, do którego prowadzi przycisk opcji.
pub fn view(id: &str) -> Option<&'static str> {
    match spec(id)?.opt {
        Opt::Go { view, .. } => Some(view),
        _ => None,
    }
}

pub fn text(id: &str, value: &str) -> Option<&'static str> {
    let s = spec(id)?;
    let Opt::Text { key, .. } = s.opt else {
        return None;
    };
    let v = value.trim();
    if v.is_empty() {
        prefs::clear(key);
    } else {
        prefs::put(key, v);
    }
    Some(s.entry)
}

/// Klucze opcji wpisu do „Przywróć domyślne”.
pub fn keys(entry: &str) -> impl Iterator<Item = &'static str> + '_ {
    SPECS
        .iter()
        .filter(move |s| s.entry == entry)
        .filter_map(|s| match s.opt {
            Opt::Range { key, .. }
            | Opt::Flag { key, .. }
            | Opt::Hide { key }
            | Opt::Select { key, .. }
            | Opt::Text { key, .. } => Some(key),
            Opt::Note | Opt::Go { .. } => None,
        })
}

/// Sekundy przenikania z ustawień (getCrossfadeSeconds).
pub fn crossfade_secs() -> f64 {
    number("zenith_crossfade_secs", 2.0, 12.0, 6.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_map_steps_to_values_and_back() {
        let Opt::Range { min, max, step, .. } = spec("duck-on-voice:level").unwrap().opt else {
            panic!()
        };
        assert_eq!(((max - min) / step).round() as i32 + 1, 10);
        assert_eq!(shown(0.2, Unit::Pct), "20%");
        assert!(spec("crossfade:secs").is_some() && spec("crossfade").is_none());
        assert_eq!(keys("crossfade").count(), 2);
    }
}
