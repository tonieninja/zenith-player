// Ustawienia słuchania z bazy do silnika: przy starcie i po każdej zmianie w ustawieniach.
use serde_json::Value;
use zenith_player_lib::native_audio::{self as na, headless, Cmd, NormLevel};
use zenith_player_lib::{self as zp, prefs};

pub const OUTPUT: &str = "zenith_audio_output";
pub const EXCLUSIVE: &str = "zenith_audio_exclusive";
pub const PAUSE_ON_LOSS: &str = "zenith_audio_pause_on_loss";

/// Wyjście dźwięku osobno od apply(): tryb wyłączny budzi urządzenie, więc tylko przy starcie i po zmianie.
pub fn output() {
    na::zaudio_set_output_device(prefs::value(OUTPUT).filter(|n| !n.is_empty()));
    na::zaudio_set_pause_on_loss(flag(PAUSE_ON_LOSS, false));
    if cfg!(windows) {
        na::zaudio_set_exclusive(flag(EXCLUSIVE, false));
    }
}

/// Wynik skrótu „przełącz wyjście”: nazwa nowego albo powód, dla którego zostało stare.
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
    let tone = if key == "outputNow" { crate::toast::Tone::Success } else { crate::toast::Tone::Info };
    crate::toast::push(&t.get(key).replace("{name}", name), tone);
    crate::settings::refresh();
}

/// Czemu silnik nie gra bit-perfect (odmowa trybu wyłącznego albo resampling).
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

/// Balans w procentach: -100 to tylko lewy kanał, 100 tylko prawy.
pub fn balance() -> i32 {
    prefs::value("zenith_balance")
        .and_then(|v| v.parse::<f64>().ok())
        .map_or(0, |v| v.round().clamp(-100.0, 100.0) as i32)
}

pub fn apply() {
    na::zaudio_cmd(Cmd::Listening {
        night: flag("zenith_night_mode", false),
        mono: flag("zenith_mono_audio", false),
        balance: f64::from(balance()) / 100.0,
    });
    let pause = prefs::value("zenith_fade_pause_ms").and_then(|v| v.parse().ok()).unwrap_or(280);
    na::zaudio_cmd(Cmd::Ramps {
        pause: if crate::settings::plugin_on("fade-on-pause") { pause } else { 0 },
        volume: crate::settings::plugin_on("smooth-volume"),
    });
    na::zaudio_cmd(Cmd::SkipSilence {
        on: flag("zenith_skip_silence", false) || crate::effects::trims_episode(),
    });
    na::zaudio_cmd(Cmd::TrimTails {
        on: flag("zenith_trim_tails", false),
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
    crate::eq::apply(crate::settings::plugin_on("equalizer"));
    plan();
    devices();
    lights();
}

fn led() -> [u8; 3] {
    let snap = headless::shown_snapshot();
    crate::appearance::led_color(!snap.paused && snap.has_source)
}

/// Nowa okładka albo pauza: kolor czeka w silniku, wątek pada sam go odbiera.
pub fn pad_led() {
    let [r, g, b] = led();
    let _ = zp::dualsense_set_led(r, g, b);
    lights();
}

/// Światła komputera; przy przesyłaniu widmo stoi, więc wtedy wracają do swojego trybu.
fn lights() {
    let snap = headless::shown_snapshot();
    let playing = !snap.paused && snap.has_source && zp::cast_live().is_none();
    let color = crate::appearance::led_color(true);
    zp::lights(crate::settings::plugin_on("openrgb"), playing, color);
}

/// Mikrofon ściszania i pad: oba czekają na sprzęt, więc wątek obok, i tylko po zmianie ustawień.
fn devices() {
    use std::sync::Mutex;
    static SENT: Mutex<(Option<(f64, f64)>, bool)> = Mutex::new((None, false));
    let on = crate::settings::plugin_on;
    let duck = on("duck-on-voice").then(crate::plugin_opts::duck);
    let pad = on("dualsense-pad");
    let led = led();
    zp::rt::spawn_blocking(move || {
        // blokada na cały czas zmiany, bo szybkie kliknięcia inaczej wyprzedzałyby się między wątkami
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
            // dioda nie mruga po naciśnięciu przycisku pada; akcje idą prosto do silnika, a okno o nich nie wie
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

/// Pola planu z ustawień.
// blokady wykonawców, AI, ukryte, wyłącznik i przekazanie zostają z zapisanego planu
fn plan() {
    let on = crate::settings::plugin_on;
    let crossfade = if on("crossfade") {
        crate::plugin_opts::crossfade_secs()
    } else {
        0.0
    };
    headless::set_plan_value("crossfade", Value::from(crossfade));
    headless::set_plan_value("automix", Value::from(flag("zenith_automix", false)));
    // album sprawdza silnik (other_album), więc wystarczy sama zgoda na przejścia bez przerwy
    headless::set_plan_value("gapless", Value::from(flag("zenith_gapless_albums", true)));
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
    ] {
        plugins[k] = v;
    }
    headless::set_plan_value("plugins", plugins);
    // niedokończony wpis z pola ustawień nie może po cichu wyłączyć statusu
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
