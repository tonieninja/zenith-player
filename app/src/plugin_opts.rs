// Opcje pod rozwiniętym wierszem wtyczki jak PLUGIN_OPTIONS: suwaki, przełączniki, listy i pola zapisane w prefs.
use crate::ui::{SetRow, Settings};
use slint::ComponentHandle;
use crate::toast::{self, Tone};
use std::cell::RefCell;
use zenith_player_lib::{self as zp, prefs};

#[derive(Clone, Copy)]
enum Unit {
    Secs,
    Ms,
    Pct,
    Db,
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
    /// Zapisane jest ukrycie, więc przełącznik pokazuje odwrotność.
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
    /// Sam akapit.
    Note,
    /// Poziom mikrofonu z progami ściszania.
    Meter,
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
const HEARD_MB: &[(&str, &str)] = &[
    ("0", "reverbOff"),
    ("512", "512 MB"),
    ("1024", "1 GB"),
    ("2048", "2 GB"),
    ("5120", "5 GB"),
    ("10240", "10 GB"),
];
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
// bez 1080p: jego dekoder bierze ponad 50 MB i pod limitem pamięci okna kończy błędem
const VIDEO_HEIGHTS: &[(&str, &str)] = &[(crate::video::TOP, "360p"), ("720", "720p")];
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
const SHAPES: &[(&str, &str)] = &[
    ("adaptive", "shapeAdaptive"),
    ("even", "shapeEven"),
    ("overlap", "shapeOverlap"),
    ("gap", "shapeGap"),
];
/// Sekundy przejścia po kliknięciu; najdłuższe i tak przycina długość płynnego przejścia.
const SKIPS: &[(&str, &str)] = &[
    ("0", "skipCut"),
    ("0.35", "skipShort"),
    ("1.2", "skipSmooth"),
    ("99", "skipFull"),
];
const STRENGTHS: &[(&str, &str)] = &[("1", "reverbLight"), ("2", "normNormal"), ("3", "reverbStrong")];
/// Procent wysokości widoku.
const SIZES: &[(&str, &str)] = &[
    ("8", "overlaySizeSm"),
    ("13", "overlaySizeMd"),
    ("22", "overlaySizeLg"),
];
const WAVES: &[(&str, &str)] = &[("bars", "waveBars"), ("smooth", "waveSmooth")];
const FADE_PAUSE: &str = "zenith_fade_pause_ms";
const FADE_RESUME: &str = "zenith_fade_resume_ms";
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
    Spec { when: None, entry: "podcasts", id: "back", name: "episodeBack", desc: "",
        opt: Opt::Range { key: "zenith_episode_back", min: 5.0, max: 60.0, step: 5.0, default: 15.0, unit: Unit::Secs } },
    Spec { when: None, entry: "podcasts", id: "forward", name: "episodeForward", desc: "",
        opt: Opt::Range { key: "zenith_episode_forward", min: 5.0, max: 60.0, step: 5.0, default: 30.0, unit: Unit::Secs } },
    Spec { when: None, entry: "podcasts", id: "silence", name: "episodeSilence", desc: "episodeSilenceDesc",
        opt: Opt::Flag { key: "zenith_episode_silence", default: false } },
    Spec { when: None, entry: "crossfade", id: "secs", name: "crossfadeDuration", desc: "crossfadeDurationDesc",
        opt: Opt::Range { key: "zenith_crossfade_secs", min: 1.0, max: 15.0, step: 1.0, default: 6.0, unit: Unit::Secs } },
    Spec { when: None, entry: "crossfade", id: "shape", name: "crossfadeShape", desc: "crossfadeShapeDesc",
        opt: Opt::Select { key: "zenith_crossfade_shape", values: SHAPES, default: "adaptive" } },
    Spec { when: None, entry: "crossfade", id: "skip", name: "crossfadeSkip", desc: "",
        opt: Opt::Select { key: "zenith_crossfade_skip", values: SKIPS, default: "1.2" } },
    Spec { when: None, entry: "crossfade", id: "automix", name: "automix", desc: "automixDesc",
        opt: Opt::Flag { key: "zenith_automix", default: false } },
    Spec { when: None, entry: "fade-on-pause", id: "ms", name: "fadePauseMs", desc: "",
        opt: Opt::Range { key: FADE_PAUSE, min: 0.0, max: 2000.0, step: 20.0, default: 280.0, unit: Unit::Ms } },
    Spec { when: None, entry: "fade-on-pause", id: "resume", name: "fadeResumeMs", desc: "",
        opt: Opt::Range { key: FADE_RESUME, min: 0.0, max: 2000.0, step: 20.0, default: 280.0, unit: Unit::Ms } },
    Spec { when: None, entry: "smooth-volume", id: "ms", name: "volumeRampMs", desc: "",
        opt: Opt::Range { key: "zenith_volume_ramp_ms", min: 60.0, max: 1000.0, step: 20.0, default: 180.0, unit: Unit::Ms } },
    Spec { when: None, entry: "volume-step", id: "wheel", name: "volumeStepWheel", desc: "",
        opt: Opt::Range { key: "zenith_volume_step_wheel", min: 0.01, max: 0.1, step: 0.01, default: 0.02, unit: Unit::Pct } },
    Spec { when: None, entry: "volume-step", id: "keys", name: "volumeStepKeys", desc: "",
        opt: Opt::Range { key: zp::native_audio::headless::VOLUME_STEP, min: 0.01, max: 0.2, step: 0.01, default: 0.05, unit: Unit::Pct } },
    Spec { when: None, entry: "auto-pause-blur", id: "wait", name: "blurDelay", desc: "",
        opt: Opt::Range { key: "zenith_blur_wait", min: 0.0, max: 60.0, step: 5.0, default: 0.0, unit: Unit::Secs } },
    Spec { when: None, entry: "auto-pause-blur", id: "resume", name: "blurResume", desc: "",
        opt: Opt::Flag { key: "zenith_blur_resume", default: false } },
    Spec { when: None, entry: "skip-silence", id: "keep", name: "silenceKeep", desc: "",
        opt: Opt::Range { key: "zenith_silence_keep", min: 0.1, max: 3.0, step: 0.1, default: 0.3, unit: Unit::Secs } },
    Spec { when: None, entry: "skip-silence", id: "db", name: "silencePeak", desc: "",
        opt: Opt::Range { key: "zenith_silence_db", min: -70.0, max: -30.0, step: 5.0, default: -50.0, unit: Unit::Db } },
    Spec { when: None, entry: "trim-tails", id: "db", name: "silencePeak", desc: "",
        opt: Opt::Range { key: "zenith_tail_db", min: -65.0, max: -25.0, step: 5.0, default: -45.0, unit: Unit::Db } },
    Spec { when: None, entry: "chorus-preview", id: "span", name: "chorusSpan", desc: "",
        opt: Opt::Range { key: "zenith_chorus_span", min: 5.0, max: 30.0, step: 5.0, default: 15.0, unit: Unit::Secs } },
    Spec { when: None, entry: "chorus-preview", id: "hold", name: "chorusHold", desc: "",
        opt: Opt::Range { key: "zenith_chorus_hold", min: 200.0, max: 1000.0, step: 50.0, default: 350.0, unit: Unit::Ms } },
    Spec { when: None, entry: "night-mode", id: "strength", name: "fxStrength", desc: "",
        opt: Opt::Select { key: "zenith_night_strength", values: STRENGTHS, default: "2" } },
    Spec { when: None, entry: "crossfeed", id: "strength", name: "fxStrength", desc: "",
        opt: Opt::Select { key: "zenith_crossfeed_strength", values: STRENGTHS, default: "2" } },
    Spec { when: None, entry: "ambient-glow", id: "strength", name: "fxStrength", desc: "",
        opt: Opt::Range { key: "zenith_glow", min: 0.15, max: 1.0, step: 0.05, default: 0.45, unit: Unit::Pct } },
    Spec { when: None, entry: "visualizer", id: "height", name: "visHeight", desc: "",
        opt: Opt::Select { key: "zenith_vis_height", values: SIZES, default: "13" } },
    Spec { when: None, entry: "wave-seek", id: "style", name: "skin", desc: "",
        opt: Opt::Select { key: "zenith_wave_style", values: WAVES, default: "bars" } },
    Spec { when: None, entry: "window-title", id: "pattern", name: "titlePattern", desc: "titlePatternDesc",
        opt: Opt::Text { key: "zenith_title_pattern", placeholder: "{artist} - {title} | Zenith" } },
    Spec { when: None, entry: "track-notify", id: "front", name: "notifyFront", desc: "",
        opt: Opt::Flag { key: zp::NOTIFY_FRONT, default: false } },
    Spec { when: None, entry: "track-notify", id: "cover", name: "notifyCover", desc: "",
        opt: Opt::Flag { key: zp::NOTIFY_COVER, default: true } },
    Spec { when: None, entry: "sponsorblock", id: "music_offtopic", name: "sbNonMusic", desc: "",
        opt: Opt::Flag { key: "zenith_sb_music_offtopic", default: true } },
    Spec { when: None, entry: "sponsorblock", id: "sponsor", name: "sbSponsor", desc: "",
        opt: Opt::Flag { key: "zenith_sb_sponsor", default: true } },
    Spec { when: None, entry: "sponsorblock", id: "selfpromo", name: "sbSelf", desc: "",
        opt: Opt::Flag { key: "zenith_sb_selfpromo", default: true } },
    Spec { when: None, entry: "sponsorblock", id: "interaction", name: "sbInteraction", desc: "",
        opt: Opt::Flag { key: "zenith_sb_interaction", default: true } },
    Spec { when: None, entry: "sponsorblock", id: "intro", name: "sbIntro", desc: "",
        opt: Opt::Flag { key: "zenith_sb_intro", default: false } },
    Spec { when: None, entry: "sponsorblock", id: "outro", name: "sbOutro", desc: "",
        opt: Opt::Flag { key: "zenith_sb_outro", default: false } },
    Spec { when: None, entry: "sponsorblock", id: "preview", name: "sbPreview", desc: "",
        opt: Opt::Flag { key: "zenith_sb_preview", default: false } },
    Spec { when: None, entry: "openrgb", id: "pulse", name: "rgbPulse", desc: "",
        opt: Opt::Flag { key: "zenith_openrgb_pulse", default: true } },
    Spec { when: None, entry: "openrgb", id: "bright", name: "rgbBright", desc: "",
        opt: Opt::Range { key: "zenith_openrgb_bright", min: 0.1, max: 1.0, step: 0.1, default: 1.0, unit: Unit::Pct } },
    Spec { when: None, entry: "music-video", id: "top", name: "videoQuality", desc: "videoQualityDesc",
        opt: Opt::Select { key: crate::video::TOP_KEY, values: VIDEO_HEIGHTS, default: crate::video::TOP } },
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
    Spec { when: None, entry: "duck-on-voice", id: "meter", name: "", desc: "", opt: Opt::Meter },
    Spec { when: None, entry: "discord-rpc", id: "list", name: "discordList", desc: "discordListDesc",
        opt: Opt::Select { key: "zenith_discord_list", values: DISCORD_LISTS, default: "song" } },
    Spec { when: None, entry: "discord-rpc", id: "paused", name: "discordOnPause", desc: "",
        opt: Opt::Flag { key: "zenith_discord_paused", default: true } },
    Spec { when: None, entry: "discord-rpc", id: "buttons", name: "discordButtons", desc: "discordButtonsDesc",
        opt: Opt::Flag { key: "zenith_discord_buttons", default: true } },
    Spec { when: None, entry: "discord-rpc", id: "app", name: "discordAppId", desc: "discordAppIdDesc",
        opt: Opt::Text { key: "zenith_discord_client_id", placeholder: "1514342633374486709" } },
    Spec { when: None, entry: "downloads", id: "hint", name: "", desc: "dlHint", opt: Opt::Note },
    Spec { when: None, entry: "downloads", id: "folder", name: "dlFolder", desc: "", opt: Opt::Note },
    Spec { when: None, entry: "downloads", id: "tags", name: "dlTags", desc: "dlTagsDesc",
        opt: Opt::Flag { key: "zenith_download_tags", default: false } },
    Spec { when: Some(("zenith_download_tags", false, true)), entry: "downloads", id: "lyrics", name: "dlLyrics", desc: "dlLyricsDesc",
        opt: Opt::Flag { key: "zenith_download_lyrics", default: true } },
    Spec { when: None, entry: "downloads", id: "liked", name: "dlLiked", desc: "dlLikedDesc",
        opt: Opt::Flag { key: "zenith_dl_liked", default: false } },
    Spec { when: None, entry: "downloads", id: "mix", name: "dlMix", desc: "dlMixDesc",
        opt: Opt::Select { key: "zenith_dl_mix", values: MIX_SIZES, default: "0" } },
    Spec { when: None, entry: "downloads", id: "only", name: "dlOnly", desc: "dlOnlyDesc",
        opt: Opt::Flag { key: zp::ONLY_SAVED, default: false } },
    Spec { when: None, entry: "downloads", id: "limit", name: "dlLimit", desc: "",
        opt: Opt::Select { key: "zenith_download_limit_gb", values: LIMITS_GB, default: "0" } },
    Spec { when: None, entry: "downloads", id: "heard", name: "heardTitle", desc: "heardDesc",
        opt: Opt::Select { key: "zenith_heard_mb", values: HEARD_MB, default: "1024" } },
    Spec { when: None, entry: "downloads", id: "list", name: "", desc: "", opt: Opt::Go { label: "openDownloads", view: "downloads" } },
    Spec { when: None, entry: "skip-ai-music", id: "note", name: "", desc: "aiListNote", opt: Opt::Note },
    Spec { when: None, entry: "dualsense-pad", id: "hint", name: "", desc: "dualSenseHint", opt: Opt::Note },
    Spec { when: None, entry: "openrgb", id: "hint", name: "", desc: "openRgbHint", opt: Opt::Note },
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
    // przed osobnym suwakiem wznowienie trwało tyle co wyciszanie
    let default = if key == FADE_RESUME { number(FADE_PAUSE, min, max, default) } else { default };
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
        Unit::Db => format!("{v} dB"),
    }
}

/// Wiersze panelu; pierwszy i ostatni domykają tło.
pub fn rows(entry: &str) -> Vec<SetRow> {
    if entry == "downloads" {
        read_files();
    }
    let specs: Vec<&Spec> = SPECS
        .iter()
        .filter(|s| s.entry == entry && s.when.is_none_or(|(k, d, want)| flag(k, d) == want))
        .collect();
    let notes = crate::linux_notes::rows(entry);
    let mut rows: Vec<SetRow> = specs
        .into_iter()
        .map(|s| {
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
                Opt::Meter => {
                    r.kind = 15;
                    meter();
                }
                Opt::Go { label, .. } => {
                    r.kind = 3;
                    r.button = tr(label).into();
                }
            }
            match r.id.as_str() {
                "discord-rpc:app" => discord(&mut r),
                "downloads:mix" => {
                    let playable = FILES.with(|f| !f.borrow().mix.is_empty());
                    r.button_2 = if playable { tr("dlPlay") } else { String::new() }.into();
                }
                "downloads:limit" => r.note = limit_note(),
                "downloads:folder" => {
                    let own = prefs::value(zp::DOWNLOAD_DIR).is_some();
                    r.kind = 3;
                    r.desc = dir_shown().into();
                    r.disabled = MOVING.get();
                    r.button = tr("dlFolderPick").into();
                    r.button_2 = if own { tr("dlFolderBack") } else { String::new() }.into();
                }
                _ => {}
            }
            r
        })
        .collect();
    let at = if entry == "dualsense-pad" { rows.len() } else { 0 };
    rows.splice(at..at, notes);
    if let Some(r) = rows.first_mut() {
        r.first = true;
    }
    if let Some(r) = rows.last_mut() {
        r.last = true;
    }
    rows
}

/// Stan połączenia pod polem z ID aplikacji: tekst i czy zielony.
fn discord_text(raw: &str) -> (String, bool) {
    if let Some(who) = raw.strip_prefix("connected:") {
        let who = Some(who.trim()).filter(|w| !w.is_empty());
        return (
            tr("discordConnected").replace("{name}", who.unwrap_or("Discord")),
            true,
        );
    }
    let text = match raw.split_once(':') {
        Some(("rejected", why)) => format!("{} ({why})", tr("discordRejected")),
        _ if raw == "no-discord" => tr("discordNoApp"),
        _ if raw == "invalid-app-id" => tr("discordBadId"),
        _ => tr("discordWaiting"),
    };
    (text, false)
}

fn discord(r: &mut SetRow) {
    let now = zp::discord_status();
    let (text, ok) = discord_text(&now);
    (r.note, r.tone) = (text.into(), i32::from(ok));
    DISCORD.with(|d| *d.borrow_mut() = now);
    crate::settings::while_open("discord-rpc", 3000, || {
        if DISCORD.with(|d| *d.borrow() != zp::discord_status()) {
            crate::settings::patch("discord-rpc:app", discord);
        }
    });
}

/// Pobrane potrzebne panelowi: rozmiar plików i utwory miksu offline, które już są na dysku.
#[derive(Default)]
struct Files {
    read: bool,
    total: u64,
    mix: Vec<serde_json::Value>,
}

thread_local! {
    static DISCORD: RefCell<String> = RefCell::default();
    static FILES: RefCell<Files> = RefCell::default();
    // wybór folderu na pobrane albo przenoszenie w toku
    static MOVING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Lista plików stoi na dysku, więc czyta ją inny wątek, a panel dostaje ją chwilę po rozwinięciu.
fn read_files() {
    if FILES.with(|f| std::mem::replace(&mut f.borrow_mut().read, true)) {
        return;
    }
    zp::rt::spawn_blocking(|| {
        let files = zp::downloads_list();
        let total = files.iter().map(|f| f.size).sum();
        let marks = crate::autodl::marks();
        let mix = files
            .iter()
            .filter(|f| marks.get(&f.id).is_some_and(|m| m == "mix"))
            .map(crate::library::download_track)
            .collect();
        let _ = slint::invoke_from_event_loop(move || {
            FILES.with(|f| {
                *f.borrow_mut() = Files {
                    read: true,
                    total,
                    mix,
                }
            });
            crate::settings::refresh();
        });
    });
}

/// Ustawienia otwarte od nowa czytają pliki jeszcze raz.
pub fn forget_files() {
    FILES.with(|f| *f.borrow_mut() = Files::default());
}

/// Ostrzeżenie od 90% limitu, zanim pobieranie odmówi.
fn near_limit(total: u64, gb: u64) -> bool {
    gb > 0 && total as f64 >= (gb << 30) as f64 * 0.9
}

fn limit_note() -> slint::SharedString {
    let gb: u64 = chosen("zenith_download_limit_gb", LIMITS_GB, "0")
        .parse()
        .unwrap_or(0);
    let total = FILES.with(|f| f.borrow().total);
    if !near_limit(total, gb) {
        return "".into();
    }
    tr("dlLimitNear")
        .replace("{size}", &crate::library::format_bytes(total))
        .replace("{limit}", &format!("{gb} GB"))
        .into()
}

fn dir_shown() -> String {
    zp::download_dir().map(|d| d.display().to_string()).unwrap_or_default()
}

/// Wybór folderu i przenoszenie trwają poza wątkiem okna; `back` wraca do folderu programu.
fn pick_dir(back: bool) {
    if MOVING.replace(true) {
        return;
    }
    crate::settings::refresh();
    zp::rt::spawn_blocking(move || {
        // bez systemowego okna wyboru (Linux bez GTK) biblioteka panikuje
        let picked = if back { Ok(Some(String::new())) } else { std::panic::catch_unwind(zp::pick_folder_blocking) };
        let done = picked.map(|dir| dir.map(|d| zp::downloads_folder(&d)));
        let _ = slint::invoke_from_event_loop(move || {
            MOVING.set(false);
            crate::settings::refresh();
            let (text, tone) = match done {
                Ok(None) => return,
                Ok(Some(Ok(0))) => (tr("dlFolderDone").replace("{dir}", &dir_shown()), Tone::Success),
                Ok(Some(Ok(n))) => (tr("dlFolderLeft").replace("{n}", &n.to_string()), Tone::Error),
                Ok(Some(Err(e))) => (toast::error_text(&e), Tone::Error),
                Err(_) => (tr("loadFailed"), Tone::Error),
            };
            toast::push_for(&text, tone, 6000);
        });
    });
}

/// „Odtwórz” przy miksie offline i folder na pobrane.
pub fn press(id: &str, which: i32) -> bool {
    if id == "downloads:folder" {
        pick_dir(which == 2);
        return true;
    }
    if id != "downloads:mix" || which != 2 {
        return false;
    }
    let mix = FILES.with(|f| f.borrow().mix.clone());
    if let Some(t) = mix.first() {
        crate::play::tracks(t, &mix, None);
    }
    true
}

/// (poziom, próg) ściszania
pub fn duck() -> (f64, f64) {
    (
        number("zenith_duck_level", 0.05, 0.5, 0.2),
        number("zenith_duck_sensitivity", 0.01, 0.15, 0.04),
    )
}

// skala miernika: głośniejsza mowa i tak jest dawno za progiem
const METER_MAX: f64 = 0.2;

/// Pierwiastek rozciąga dół skali, bo tam leżą wszystkie sensowne progi mowy.
fn meter_pos(v: f64) -> f32 {
    ((v.clamp(0.0, METER_MAX) / METER_MAX).sqrt()) as f32
}

fn meter() {
    let Some(w) = crate::settings::window() else {
        return;
    };
    let g = w.global::<Settings>();
    let at = duck().1;
    g.set_meter_on_at(meter_pos(at));
    // ściszanie puszcza dopiero przy 60% progu, żeby głośność nie skakała
    g.set_meter_off_at(meter_pos(at * 0.6));
    duck_level();
    crate::settings::while_open("duck-on-voice", 100, duck_level);
}

fn duck_level() {
    let Some(w) = crate::settings::window() else {
        return;
    };
    let (at, ducking, text) = if !crate::settings::plugin_on("duck-on-voice") {
        (0.0, false, "duckMeterIdle")
    } else {
        match zp::native_audio::zaudio_duck_meter() {
            Ok((v, true)) => (v, true, "duckMeterDucking"),
            Ok((v, _)) => (v, false, "duckMeterListening"),
            Err(_) => (0.0, false, "duckMeterNoMic"),
        }
    };
    let g = w.global::<Settings>();
    // krok pół procenta: szum mikrofonu nie odrysowuje paska dziesięć razy na sekundę
    g.set_meter((meter_pos(at) * 200.0).round() / 200.0);
    g.set_meter_ducking(ducking);
    g.set_meter_text(tr(text).into());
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
    // wyłączona wtyczka nie wczytałaby plików, które właśnie mają się pobierać
    if id == "downloads:liked" {
        crate::settings::set_plugin_on("offline-downloads", true);
        crate::autodl::soon();
    }
    if id == "downloads:only" {
        crate::topbar::refresh();
        crate::autodl::soon();
    }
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
    if id == "downloads:mix" {
        if value != "0" {
            crate::settings::set_plugin_on("offline-downloads", true);
        }
        // zmieniony rozmiar ma zadziałać od razu, a nie jutro
        prefs::clear(crate::autodl::MIXED_AT);
        crate::autodl::soon();
    }
    if id == "downloads:heard" {
        zp::heard::limit_changed();
    }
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

/// Wartość suwaka albo listy z liczbami, np. „crossfade:secs”.
pub fn level(id: &str) -> f64 {
    match spec(id).map(|s| s.opt) {
        Some(Opt::Range { key, min, max, default, .. }) => number(key, min, max, default),
        _ => pick(id).parse().unwrap_or_default(),
    }
}

pub fn pick(id: &str) -> String {
    match spec(id).map(|s| s.opt) {
        Some(Opt::Select { key, values, default }) => chosen(key, values, default),
        Some(Opt::Text { key, .. }) => prefs::value(key).unwrap_or_default(),
        _ => String::new(),
    }
}

pub fn is_on(id: &str) -> bool {
    matches!(spec(id).map(|s| s.opt), Some(Opt::Flag { key, default }) if flag(key, default))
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
            Opt::Note | Opt::Meter | Opt::Go { .. } => None,
        })
}

/// O ile sekund cofa i przewija odcinek podcastu.
pub fn episode_steps() -> [i32; 2] {
    let secs = |key, default| number(key, 5.0, 60.0, default) as i32;
    [secs("zenith_episode_back", 15.0), secs("zenith_episode_forward", 30.0)]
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
        assert_eq!(keys("crossfade").count(), 4);
    }

    #[test]
    fn every_option_the_program_reads_exists() {
        for id in ["crossfade:secs", "crossfade:skip", "night-mode:strength", "visualizer:height", "volume-step:keys"] {
            assert!(level(id) > 0.0, "{id}");
        }
        assert_eq!((pick("crossfade:shape").as_str(), pick("window-title:pattern").as_str()), ("adaptive", ""));
        for (kind, on) in zp::native_audio::SEGMENTS {
            assert_eq!(is_on(&format!("sponsorblock:{kind}")), on, "{kind}");
        }
        assert_eq!(shown(-50.0, Unit::Db), "-50 dB");
    }

    #[test]
    fn discord_status_is_green_only_when_connected() {
        let (text, ok) = discord_text("connected:Ola");
        assert!(ok && text.contains("Ola"));
        assert!(discord_text("connected:").0.contains("Discord"));
        let (text, ok) = discord_text("rejected:4000: nie");
        assert!(!ok && text.ends_with("(4000: nie)"));
        assert_eq!(discord_text("").0, tr("discordWaiting"));
    }

    #[test]
    fn limit_warns_from_ninety_percent() {
        assert!(!near_limit(u64::MAX, 0));
        assert!(!near_limit(900 << 20, 1));
        assert!(near_limit(950 << 20, 1));
    }

    #[test]
    fn meter_spreads_the_quiet_end() {
        assert_eq!(meter_pos(0.2), 1.0);
        assert_eq!(meter_pos(9.0), 1.0);
        assert!((meter_pos(0.05) - 0.5).abs() < 1e-6);
    }
}
