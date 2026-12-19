// Ustawienia słuchania z bazy do silnika jak useSound.ts: przy starcie i po każdej zmianie w ustawieniach.
use zenith_player_lib::native_audio::{self as na, Cmd, NormLevel};
use zenith_player_lib::prefs;

pub fn flag(key: &str, default: bool) -> bool {
    prefs::value(key).map_or(default, |v| v == "1")
}

/// Balans w procentach: -100 to tylko lewy kanał, 100 tylko prawy.
pub fn balance() -> i32 {
    prefs::value("zenith_balance")
        .and_then(|v| v.parse::<f64>().ok())
        .map_or(0, |v| v.round().clamp(-100.0, 100.0) as i32)
}

// shortcut: korektor (pasma, bas, PEQ) dochodzi z jego panelem w ustawieniach; do tego czasu gra płasko
pub fn apply() {
    na::zaudio_cmd(Cmd::Listening {
        night: flag("zenith_night_mode", false),
        mono: flag("zenith_mono_audio", false),
        balance: f64::from(balance()) / 100.0,
    });
    na::zaudio_cmd(Cmd::SkipSilence {
        on: flag("zenith_skip_silence", false),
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
}
