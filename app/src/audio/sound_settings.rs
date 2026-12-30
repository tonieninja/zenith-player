use serde_json::Value;
use crate::settings::plugin_options::{is_on, level, pick};
use zenith_player_lib::native_audio::{self as na, headless, Cmd, NormLevel};
use zenith_player_lib::{self as zp, prefs};

pub const OUTPUT: &str = "zenith_audio_output";
pub const EXCLUSIVE: &str = "zenith_audio_exclusive";
pub const PAUSE_ON_LOSS: &str = "zenith_audio_pause_on_loss";

pub fn output() {
    na::zaudio_set_output_device(prefs::value(OUTPUT).filter(|n| !n.is_empty()));
    na::zaudio_set_pause_on_loss(flag(PAUSE_ON_LOSS, false));
    na::zaudio_set_exclusive(flag(EXCLUSIVE, false));
}

pub fn swapped(n: &Value) {
    let t = zp::i18n::current();
    let name = match n["name"].as_str().unwrap_or("") {
        "" => t.get("audioOutputSystem"),
        name => name,
    };
    let key = match n["reason"].as_str() {
        None => "outputNow",
        Some("missing") => "outputGone",
        Some(_) => "outputNoPins",
    };
    let tone = if key == "outputNow" { crate::notifications::toast::Tone::Success } else { crate::notifications::toast::Tone::Info };
    crate::notifications::toast::push(&t.get(key).replace("{name}", name), tone);
    crate::settings::refresh();
}

pub fn exclusive_note(n: &Value) -> String {
    let t = zp::i18n::current();
    let khz = |k: &str| format!("{:.1} kHz", n[k].as_f64().unwrap_or(0.0) / 1000.0);
    match n["reason"].as_str().unwrap_or("") {
        "busy" => t.get("audioExclusiveBusy").to_string(),
        "denied" => t.get("audioExclusiveDenied").to_string(),
        "format" => t.get("audioExclusiveFormat").to_string(),
        "resampled" => t
            .get("audioExclusiveResampled")
            .replace("{from}", &khz("from"))
            .replace("{to}", &khz("to")),
        _ => t.get("audioExclusiveError").to_string(),
    }
}

pub fn flag(key: &str, default: bool) -> bool {
    prefs::value(key).map_or(default, |v| v == "1")
}

pub fn balance() -> i32 {
    prefs::value("zenith_balance")
        .and_then(|v| v.parse::<f64>().ok())
        .map_or(0, |v| v.round().clamp(-100.0, 100.0) as i32)
}

pub fn apply() {
    na::zaudio_cmd(Cmd::Listening {
        night: if flag("zenith_night_mode", false) { strength("night-mode:strength") } else { 0 },
        mono: flag("zenith_mono_audio", false),
        balance: f64::from(balance()) / 100.0,
    });
    let ms = |plugin: &str, id: &str| match crate::settings::plugin_on(plugin) {
        true => level(id) as u32,
        false => 0,
    };
    na::zaudio_cmd(Cmd::Ramps {
        pause: ms("fade-on-pause", "fade-on-pause:ms"),
        resume: ms("fade-on-pause", "fade-on-pause:resume"),
        volume: ms("smooth-volume", "smooth-volume:ms"),
    });
    skip_silence();
    na::zaudio_cmd(Cmd::TrimTails {
        on: flag("zenith_trim_tails", false),
        db: level("trim-tails:db"),
    });
    let level = match prefs::value("zenith_norm_level").as_deref() {
        Some("quiet") => NormLevel::Quiet,
        Some("loud") => NormLevel::Loud,
        _ => NormLevel::Normal,
    };
    na::zaudio_cmd(Cmd::Norm {
        on: crate::settings::plugin_on("loudness-normalization"),
        level,
    });
    crate::audio::equalizer::apply(crate::settings::plugin_on("equalizer"));
    plan();
    devices();
    lights();
}

pub fn strength(id: &str) -> u8 {
    level(id) as u8
}

pub fn skip_silence() {
    na::zaudio_cmd(Cmd::SkipSilence {
        on: flag("zenith_skip_silence", false) || crate::audio::effects::trims_episode(),
        keep: level("skip-silence:keep"),
        peak: level("skip-silence:db"),
    });
}

fn led() -> [u8; 3] {
    let snap = headless::shown_snapshot();
    crate::appearance::led_color(!snap.paused && snap.has_source)
}

pub fn pad_led() {
    let [r, g, b] = led();
    let _ = zp::dualsense_set_led(r, g, b);
    lights();
}

fn lights() {
    let snap = headless::shown_snapshot();
    let playing = !snap.paused && snap.has_source && zp::cast_live().is_none();
    let dim = level("openrgb:bright");
    let color = crate::appearance::led_color(true).map(|c| (f64::from(c) * dim).round() as u8);
    zp::lights(crate::settings::plugin_on("openrgb"), playing, color, is_on("openrgb:pulse"));
}

fn devices() {
    use std::sync::Mutex;
    static SENT: Mutex<(Option<(f64, f64)>, bool)> = Mutex::new((None, false));
    let on = crate::settings::plugin_on;
    let duck = on("duck-on-voice").then(crate::settings::plugin_options::duck);
    let pad = on("dualsense-pad");
    let led = led();
    zp::rt::spawn_blocking(move || {
        let mut sent = SENT.lock().unwrap_or_else(|p| p.into_inner());
        if sent.0 != duck {
            sent.0 = duck;
            let (level, at) = duck.unwrap_or_default();
            if let Err(e) = na::zaudio_duck(duck.is_some(), level, at) {
                zp::diag::warn(format!("[app] ducking: {e}"));
            }
        }
        if sent.1 != pad {
            sent.1 = pad;
            let done = if pad {
                zp::dualsense_set_led(led[0], led[1], led[2]).and_then(|_| zp::dualsense_start())
            } else {
                zp::dualsense_stop()
            };
            if let Err(e) = done {
                zp::diag::warn(format!("[app] dualsense: {e}"));
            }
        }
    });
}

fn plan() {
    let on = crate::settings::plugin_on;
    let crossfade = if on("crossfade") {
        level("crossfade:secs")
    } else {
        0.0
    };
    headless::set_plan_value("crossfade", Value::from(crossfade));
    headless::set_plan_value("crossfadeShape", Value::from(pick("crossfade:shape")));
    headless::set_plan_value("crossfadeSkip", Value::from(level("crossfade:skip")));
    headless::set_plan_value("automix", Value::from(flag("zenith_automix", false)));
    headless::set_plan_value("gapless", Value::from(flag("zenith_gapless_albums", true)));
    let segments: Vec<&str> = na::SEGMENTS
        .iter()
        .filter(|s| is_on(&format!("sponsorblock:{}", s.0)))
        .map(|s| s.0)
        .collect();
    let mut plugins = headless::plan_value("plugins");
    if !plugins.is_object() {
        plugins = Value::Object(Default::default());
    }
    let webhook =
        prefs::value("zenith_webhook_url").filter(|u| on("webhook") && !u.trim().is_empty());
    for (k, v) in [
        ("lastfm", Value::from(on("lastfm-scrobbler"))),
        ("listenbrainz", Value::from(on("listenbrainz-scrobbler"))),
        ("ytmHistory", Value::from(on("ytm-history"))),
        ("webhook", webhook.map_or(Value::Null, Value::from)),
        ("history", Value::from(on("play-history"))),
        ("sponsorblock", Value::from(on("sponsorblock"))),
        ("segments", Value::from(segments)),
    ] {
        plugins[k] = v;
    }
    headless::set_plan_value("plugins", plugins);
    let own = prefs::value("zenith_discord_client_id").unwrap_or_default();
    let own = own.trim();
    let id = if (17..=20).contains(&own.len()) && own.bytes().all(|b| b.is_ascii_digit()) {
        own
    } else {
        "1514342633374486709"
    };
    headless::set_plan_value("discordClientId", if on("discord-rpc") { Value::from(id) } else { Value::Null });
    headless::discord_refresh();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclusive_notes_name_the_reason_and_the_rates() {
        let note = |reason: &str| exclusive_note(&serde_json::json!({ "reason": reason, "from": 44100, "to": 48000 }));
        let resampled = note("resampled");
        assert!(resampled.contains("44.1 kHz") && resampled.contains("48.0 kHz") && !resampled.contains('{'));
        assert_ne!(note("busy"), note("denied"));
        assert_eq!(note("coś nowego"), note("error"));
    }
}
