// Ustawienia okna natywnego jak SettingsPage.tsx i registry.ts: działy, wiersze, szukanie we wszystkich językach.
use crate::ui::{AppWindow, MenuItem, SetGroup, SetItem, SetRow, Settings, Tr};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;
use zenith_player_lib::{self as zp, prefs};

pub(crate) const CATS: [&str; 13] = [
    "account",
    "playback",
    "sound",
    "filters",
    "lyrics",
    "look",
    "library",
    "shortcuts",
    "devices",
    "system",
    "advanced",
    "about",
    "plugins",
];
const GITHUB_REPO: &str = "tonieninja/zenith-player";
const DISCORD_URL: &str = "https://discord.gg/b5raDnbFQY";
const DONATE_URL: &str = "https://buymeacoffee.com/tonieninja";

#[derive(Clone, Copy)]
enum Kind {
    /// StoredFlag: klucz i wartość, gdy nic nie zapisano.
    Flag(&'static str, bool),
    /// Wtyczka: nazwa, opis i przełącznik z jej metadanych.
    Plugin,
    /// Własny wiersz z kontrolką z `own_row`.
    Own,
}

struct Entry {
    id: &'static str,
    cat: &'static str,
    text: (&'static str, &'static str),
    kind: Kind,
    /// Teksty opcji, po których też się szuka.
    options: &'static [&'static str],
}

const fn own(id: &'static str, cat: &'static str, name: &'static str, desc: &'static str) -> Entry {
    Entry {
        id,
        cat,
        text: (name, desc),
        kind: Kind::Own,
        options: &[],
    }
}

const fn own_o(
    id: &'static str,
    cat: &'static str,
    name: &'static str,
    desc: &'static str,
    options: &'static [&'static str],
) -> Entry {
    Entry {
        id,
        cat,
        text: (name, desc),
        kind: Kind::Own,
        options,
    }
}

const fn flag(
    id: &'static str,
    cat: &'static str,
    name: &'static str,
    desc: &'static str,
    key: &'static str,
    on: bool,
) -> Entry {
    Entry {
        id,
        cat,
        text: (name, desc),
        kind: Kind::Flag(key, on),
        options: &[],
    }
}

const fn plug(id: &'static str, cat: &'static str, options: &'static [&'static str]) -> Entry {
    Entry {
        id,
        cat,
        text: ("", ""),
        kind: Kind::Plugin,
        options,
    }
}

#[rustfmt::skip]
const SETTINGS: &[Entry] = &[
    own_o("google-account", "account", "accounts", "", &["login", "logout"]),
    own_o("music-taste", "account", "tasteTitle", "tasteDesc", &["tasteChoose"]),
    own("remember-login", "account", "rememberLogin", "rememberLoginDesc"),
    own("browser-session", "account", "biTitle", "biDesc"),
    plug("ytm-history", "account", &[]),
    plug("lastfm-scrobbler", "account", &["lfmApiKey", "lfmSecret", "scrobbleMain", "lastfmLove", "scrobbleOthers"]),
    plug("listenbrainz-scrobbler", "account", &["lbToken", "lbServer", "scrobbleMain", "scrobbleOthers"]),
    plug("discord-rpc", "account", &["discordList", "discordOnPause", "discordButtons", "discordAppId", "discordAppIdDesc"]),
    plug("remember-session", "playback", &["rememberQueue", "queueStart", "queueStartDesc", "rememberShuffle", "rememberLoop", "rememberVolume", "fixedVolumeLevel", "rememberMuted", "rememberRemaining"]),
    flag("autoplay", "playback", "queueAutoplay", "queueAutoplayDesc", "zenith_autoplay_similar", true),
    own_o("audio-quality", "playback", "audioQuality", "audioQualityDesc", &["audioQualityMetered", "audioQualityMeteredDesc", "audioQualityFile", "audioQualityFileDesc"]),
    plug("crossfade", "playback", &["crossfadeDuration", "automix", "automixDesc"]),
    flag("gapless", "playback", "gaplessAlbums", "gaplessAlbumsDesc", "zenith_gapless_albums", true),
    flag("skip-silence", "playback", "skipSilence", "skipSilenceDesc", "zenith_skip_silence", false),
    flag("trim-tails", "playback", "trimTails", "trimTailsDesc", "zenith_trim_tails", false),
    plug("fade-on-pause", "playback", &["fadePauseMs"]),
    plug("smooth-volume", "playback", &[]),
    plug("auto-pause-blur", "playback", &[]),
    flag("keep-awake", "playback", "keepAwake", "keepAwakeDesc", "zenith_keep_awake", false),
    own_o("audio-output", "sound", "audioOutput", "audioOutputDesc", &["audioPauseOnLoss", "audioPauseOnLossDesc", "audioExclusive", "audioExclusiveDesc"]),
    plug("loudness-normalization", "sound", &["normLevel", "normQuiet", "normNormal", "normLoud"]),
    flag("night-mode", "sound", "nightMode", "nightModeDesc", "zenith_night_mode", false),
    flag("mono-audio", "sound", "monoAudio", "monoAudioDesc", "zenith_mono_audio", false),
    own("balance", "sound", "balance", "balanceDesc"),
    plug("equalizer", "sound", &["eqPreset", "eqBass", "eqBassDesc", "peqTitle", "peqDesc"]),
    plug("skip-disliked", "filters", &[]),
    plug("hide-explicit", "filters", &[]),
    plug("restricted-mode", "filters", &[]),
    plug("block-artists", "filters", &[]),
    plug("skip-ai-music", "filters", &["aiListNote"]),
    plug("sponsorblock", "filters", &[]),
    flag("age-bypass", "filters", "ageBypass", "ageBypassDesc", "zenith_age_bypass", true),
    own("hidden-tracks", "filters", "hiddenTracks", ""),
    own("hidden-shelves", "filters", "hiddenShelves", ""),
    own_o("lyrics-sources", "lyrics", "lyricsSources", "lyricsSourcesDesc", &["lyricsUpgrade", "lyricsUpgradeDesc"]),
    plug("smart-lyrics", "lyrics", &[]),
    flag("lyrics-translate", "lyrics", "lyricsTranslate", "lyricsTranslateDesc", "zenith_lyrics_translate", false),
    flag("lyrics-romanize", "lyrics", "lyricsRomanize", "lyricsRomanizeDesc", "zenith_lyrics_romanize", false),
    flag("lyrics-furigana", "lyrics", "lyricsFurigana", "lyricsFuriganaDesc", "zenith_lyrics_furigana", false),
    flag("light-lyrics", "lyrics", "lightLyrics", "lightLyricsDesc", "zenith_light_lyrics", false),
    own("lyrics-offset", "lyrics", "lyricsSyncOffset", "lyricsSyncOffsetDesc"),
    plug("lyrics-overlay", "lyrics", &["highContrastLyrics", "highContrastLyricsDesc", "overlayFontSize", "overlayPosition", "overlayOpacity", "overlayHideMeta"]),
    plug("second-screen-lyrics", "lyrics", &["secondScreenHideMeta"]),
    own_o("karaoke", "lyrics", "settingKaraoke", "settingKaraokeDesc", &["karaokeHow", "karaokeModel", "karaokeGpu", "karaokeLimit", "karaokeRemove"]),
    own("language", "look", "language", "languageDesc"),
    own("region", "look", "region", "regionDesc"),
    own("start-page", "look", "startPage", "startPageDesc"),
    own("theme", "look", "theme", "themeDesc"),
    own_o("skin", "look", "skin", "skinDesc", &["skinContrast"]),
    own_o("colors", "look", "colors", "colorsDesc", &["colorSource", "colorSourceDesc", "colorSourceOwn", "colorSourceCover", "colorSourceSystem", "colorPrimary", "colorPrimaryDesc", "colorSecondary", "colorSecondaryDesc"]),
    own("window-glass", "look", "glass", "glassDesc"),
    own("font", "look", "font", "fontDesc"),
    own_o("zoom", "look", "zoom", "zoomDesc", &["zoomIn", "zoomOut"]),
    own("app-icon", "look", "appIcon", "appIconDesc"),
    plug("discover", "look", &[]),
    plug("ambient-glow", "look", &[]),
    plug("animated-cover", "look", &[]),
    plug("music-video", "look", &[]),
    plug("visualizer", "look", &[]),
    plug("dislike-count", "look", &[]),
    flag("wave-seek", "look", "waveSeek", "waveSeekDesc", "zenith_wave_seekbar", false),
    plug("mini-player", "look", &["miniCard", "miniLyrics", "miniShowPlay", "miniShowSeek", "miniShowLike", "miniShowVolume"]),
    own("panel-gap", "look", "panelGap", "panelGapDesc"),
    own("custom-css", "look", "customCss", "customCssDesc"),
    own_o("local-files", "library", "localTitle", "localDesc", &["localAdd"]),
    own_o("downloads", "library", "settingDownloads", "settingDownloadsDesc", &["dlTags", "dlTagsDesc", "dlLyrics", "dlLiked", "dlMix", "dlMixDesc", "dlLimit", "dlExportFormat", "dlOpenFolder"]),
    plug("play-history", "library", &["historyImport", "historyImportDesc", "historyClear"]),
    own("playlist-manager", "library", "pmOpen", "settingPlaylistsDesc"),
    own("move-music", "library", "moveTitle", "moveSettingDesc"),
    own_o("backup", "library", "backupTitle", "backupDesc", &["backupExport", "backupImport"]),
    plug("keyboard-shortcuts", "shortcuts", &[]),
    plug("global-hotkeys", "shortcuts", &["hkHint"]),
    plug("media-session", "shortcuts", &[]),
    plug("taskbar-buttons", "shortcuts", &[]),
    plug("remote-control", "devices", &["remoteUrl", "remotePairMode", "remotePort", "remotePin", "relayRemote"]),
    own_o("handoff", "devices", "handoffTitle", "handoffDesc", &["handoffCopy", "handoffJoin", "relayServer", "relayServerDesc"]),
    own_o("autostart", "system", "autostartTitle", "autostartDesc", &["autostartMinimized", "autostartMinimizedDesc"]),
    plug("system-tray", "system", &[]),
    plug("track-notify", "system", &[]),
    flag("release-notify", "system", "releaseNotify", "releaseNotifyDesc", "zenith_release_notify", false),
    plug("window-title", "system", &[]),
    plug("zenith-links", "system", &[]),
    own_o("updates", "system", "checkUpdates", "", &["appVersion"]),
    own("auto-update", "system", "autoUpdateTitle", "autoUpdateDesc"),
    flag("beta-updates", "system", "betaUpdates", "betaUpdatesDesc", "zenith_beta_updates", false),
    own_o("local-api", "advanced", "apiTitle", "apiDesc", &["apiHint", "apiCopyMcp", "apiCopyToken"]),
    plug("webhook", "advanced", &["webhookUrl", "webhookUrlDesc"]),
    plug("preload-next", "advanced", &["preloadDepth", "preloadDepthDesc"]),
    own("proxy", "advanced", "proxyTitle", "proxyDesc"),
    own_o("logs", "advanced", "logsTitle", "logsDesc", &["logsCopy"]),
    own_o("releases", "about", "downloadPage", "aboutLegal", &["openRelease"]),
    own("report", "about", "reportTitle", "reportDesc"),
    flag("crash-reports", "about", "crashReports", "crashReportsDesc", "zenith_crash_reports", true),
    own("replay-onboarding", "about", "replayOnboarding", "replayOnboardingDesc"),
    own_o("license", "about", "licenseTitle", "licenseDesc", &["licenseView", "licenseRead"]),
    own("community", "about", "communityTitle", "communityDesc"),
    own("support", "about", "supportApp", "supportAppDesc"),
    plug("duck-on-voice", "plugins", &["duckLevel", "duckSensitivity"]),
    plug("dualsense-pad", "plugins", &["dualSenseHint"]),
    plug("listening-room", "plugins", &["roomCreate", "roomJoin"]),
    own_o("user-plugins", "plugins", "userPlugins", "userPluginsDesc", &["userPluginInstall"]),
];

/// Klucze, które „Przywróć domyślne” usuwa przy własnych wierszach (reset z registry.ts).
const RESET: &[(&str, &[&str])] = &[
    ("equalizer", &crate::eq::KEYS),
    (
        "audio-output",
        &[
            crate::sound::OUTPUT,
            crate::sound::EXCLUSIVE,
            crate::sound::PAUSE_ON_LOSS,
        ],
    ),
    (
        "audio-quality",
        &[
            "zenith_quality",
            "zenith_quality_metered",
            "zenith_quality_file",
        ],
    ),
    ("region", &["zenith_region"]),
    ("start-page", &["zenith_start_page"]),
    ("auto-update", &["zenith_auto_update_install"]),
    ("theme", &["zenith_theme"]),
    ("skin", &["zenith_skin"]),
    (
        "colors",
        &[
            "zenith_color_source",
            "zenith_color_primary",
            "zenith_color_secondary",
        ],
    ),
    ("window-glass", &["zenith_glass"]),
    ("font", &["zenith_font"]),
    ("app-icon", &["zenith_app_icon"]),
    ("panel-gap", &[PANEL_GAP]),
    ("balance", &["zenith_balance"]),
    ("lyrics-offset", &["zenith_lyrics_sync_offset_ms"]),
];

struct Plugin {
    id: &'static str,
    name: &'static str,
    desc: &'static str,
    default: bool,
    always: bool,
    extra: &'static str,
    platforms: &'static str,
}

/// Metadane wtyczek z src/plugins (`.numeracja/skrypty/plugins-gen.mjs`).
fn plugins() -> &'static [Plugin] {
    static ALL: OnceLock<Vec<Plugin>> = OnceLock::new();
    ALL.get_or_init(|| {
        include_str!("plugins-table.txt")
            .lines()
            .filter_map(|l| {
                let f: Vec<&'static str> = l.split('\t').collect();
                Some(Plugin {
                    id: f.first()?,
                    name: f.get(1)?,
                    desc: f.get(2)?,
                    default: match *f.get(3)? {
                        "true" => true,
                        "!isLinuxDesktop()" => !cfg!(target_os = "linux"),
                        _ => false,
                    },
                    always: f.get(4) == Some(&"true"),
                    extra: f.get(5).copied().unwrap_or(""),
                    platforms: f.get(6).copied().unwrap_or(""),
                })
            })
            .collect()
    })
}

fn plugin(id: &str) -> Option<&'static Plugin> {
    plugins().iter().find(|p| p.id == id)
}

/// Włączona wtyczka: zapis z ustawień albo jej wartość domyślna.
pub fn plugin_on(id: &str) -> bool {
    match plugin(id) {
        Some(p) if p.always => true,
        p => prefs::plugin_flag(id).unwrap_or(p.is_some_and(|p| p.default)),
    }
}

/// Wybór użytkownika, który tryb awaryjny tylko zawiesza: lista dodatków ma go pokazać i dać zmienić.
fn picked(id: &str) -> bool {
    match plugin(id) {
        Some(p) if p.always => true,
        p => prefs::plugin_choice(id).unwrap_or(p.is_some_and(|p| p.default)),
    }
}

pub fn set_plugin_on(id: &str, on: bool) {
    set_plugin(id, on);
}

fn set_plugin(id: &str, on: bool) {
    let mut all: serde_json::Map<String, serde_json::Value> =
        prefs::value("zenith_plugins_enabled")
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
    all.insert(id.to_string(), on.into());
    prefs::put(
        "zenith_plugins_enabled",
        &serde_json::Value::Object(all).to_string(),
    );
    if id == crate::room::ID && !on {
        crate::room::leave();
    }
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

const OS: &str = if cfg!(windows) {
    "windows"
} else if cfg!(target_os = "macos") {
    "macos"
} else {
    "linux"
};

fn os_name(os: &str) -> &str {
    match os {
        "windows" => "Windows",
        "macos" => "macOS",
        _ => "Linux",
    }
}

/// settingText: nazwa i opis w danym języku; wtyczki z pluginName_ albo z metadanych.
fn text_in(e: &Entry, t: &zp::i18n::Texts) -> (String, String) {
    if let Kind::Plugin = e.kind {
        let p = plugin(e.id);
        let name = t
            .find(&format!("pluginName_{}", e.id))
            .or(p.map(|p| p.name))
            .unwrap_or(e.id);
        let desc = t
            .find(&format!("pluginDesc_{}", e.id))
            .or(p.map(|p| p.desc))
            .unwrap_or("");
        return (name.to_string(), desc.to_string());
    }
    let desc = if e.text.1.is_empty() {
        ""
    } else {
        t.get(e.text.1)
    };
    (t.get(e.text.0).to_string(), desc.to_string())
}

/// settingUnavailable: powód, dla którego opcja tu nie działa; pusty, gdy działa.
fn unavailable(e: &Entry) -> String {
    let only = |systems: &str| tr("settingOnlyOn").replace("{systems}", systems);
    if let Some(p) = plugin(e.id).filter(|_| matches!(e.kind, Kind::Plugin)) {
        if !p.platforms.is_empty() && !p.platforms.split(',').any(|o| o == OS) {
            return only(
                &p.platforms
                    .split(',')
                    .map(os_name)
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
    }
    // bez karty dźwiękowej silnik nie wstaje, a te opcje działają tylko w nim (engine: true w registry.ts)
    if matches!(
        e.id,
        "skip-silence"
            | "trim-tails"
            | "audio-output"
            | "night-mode"
            | "mono-audio"
            | "balance"
            | "karaoke"
            | "wave-seek"
    ) && !zp::native_audio::available()
    {
        return tr("settingNeedsEngine");
    }
    match e.id {
        "window-glass" if !cfg!(windows) => only("Windows 11"),
        "window-glass" if !zp::glass_supported() => only("Windows 11 22H2"),
        "app-icon" if cfg!(target_os = "macos") => only("Windows, Linux"),
        // 5.0 nie ma już stron w przeglądarce, więc arkusz nie ma do czego się przyczepić (DECYZJE 15.12)
        "custom-css" => tr("customCssGone"),
        "release-notify" if cfg!(target_os = "macos") => only("Windows, Linux"),
        _ => String::new(),
    }
}

fn json_has(key: &str) -> bool {
    prefs::value(key)
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .is_some_and(|v| match v {
            serde_json::Value::Array(a) => !a.is_empty(),
            serde_json::Value::Object(o) => !o.is_empty(),
            _ => false,
        })
}

const HIDDEN_TRACKS: &str = "zenith_hidden_tracks";
const LOCAL_API: &str = "zenith_local_api";
const API_BASE: &str = "http://127.0.0.1:47815";

#[derive(Default)]
struct ProxyUi {
    /// Zapisany adres z zakrytym hasłem; None, dopóki nie przeczytany.
    saved: Option<String>,
    draft: Option<String>,
    note: Option<&'static str>,
    error: String,
}

thread_local! {
    static PROXY: RefCell<ProxyUi> = RefCell::default();
    static API_TOKEN: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn proxy_error(e: &str) -> String {
    match e {
        "address" => tr("proxyBadAddress"),
        "login" => tr("proxyBadLogin"),
        "connect" => tr("proxyNoConnection"),
        "unreadable" => tr("proxyUnreadable"),
        _ => e.to_string(),
    }
}

/// Zapis sprawdza proxy w sieci, więc trwa do kilku sekund poza wątkiem okna.
fn proxy_save() {
    let address = PROXY.with(|p| {
        let mut p = p.borrow_mut();
        let a = p.draft.clone().or(p.saved.clone()).unwrap_or_default();
        p.error.clear();
        p.note = (!a.trim().is_empty()).then_some("proxyChecking");
        a
    });
    rerender();
    zp::rt::spawn(async move {
        let got = zp::proxy_set(address).await;
        let _ = slint::invoke_from_event_loop(move || {
            PROXY.with(|p| {
                let mut p = p.borrow_mut();
                match got {
                    Ok(a) => {
                        p.note = Some(match (a.restart, a.address.is_empty()) {
                            (true, _) => "proxyRestart",
                            (_, false) => "proxyOn",
                            _ => "proxyOff",
                        });
                        p.saved = Some(a.address);
                        p.draft = None;
                    }
                    Err(e) => {
                        p.note = None;
                        p.error = proxy_error(&e);
                    }
                }
            });
            rerender();
        });
    });
}

/// Serwer żyje w silniku, więc rusza przy starcie aplikacji, a nie dopiero po otwarciu ustawień.
pub fn start_local_api() {
    if prefs::value(LOCAL_API).as_deref() != Some("1") {
        return;
    }
    zp::rt::spawn(async {
        let got = zp::local_api_start().await;
        let _ = slint::invoke_from_event_loop(move || match got {
            Ok(t) => {
                API_TOKEN.with(|a| *a.borrow_mut() = Some(t));
                rerender();
            }
            Err(e) => crate::toast::push_for(
                &format!("{}: {e}", tr("apiError")),
                crate::toast::Tone::Error,
                6000,
            ),
        });
    });
}

pub(crate) fn copy(text: &str, done: &str) -> bool {
    let ok = arboard::Clipboard::new()
        .and_then(|mut c| c.set_text(text.to_string()))
        .is_ok();
    let (msg, tone) = if ok {
        (tr(done), crate::toast::Tone::Success)
    } else {
        (tr("loadFailed"), crate::toast::Tone::Error)
    };
    crate::toast::push(&msg, tone);
    ok
}

thread_local! {
    // eksport lub import kopii trwa: przyciski są wtedy wyłączone
    static BUSY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static JOIN_CODE: RefCell<String> = RefCell::default();
    static RELAY_SERVER: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Kopia zapasowa poza wątkiem okna; `job` zwraca tekst toastu, a restart wyłącza okno po imporcie.
fn backup(import: bool) {
    let path = if import {
        match zp::pick_file_blocking("Zenith backup", &["json"]) {
            Some(p) => Some(p),
            None => return,
        }
    } else {
        None
    };
    BUSY.set(true);
    rerender();
    zp::rt::spawn_blocking(move || {
        let done = match &path {
            Some(p) => zp::backup_import(p).map(|skipped| (true, skipped.to_string())),
            None => zp::backup_export().map(|path| (false, path)),
        };
        let _ = slint::invoke_from_event_loop(move || {
            BUSY.set(false);
            rerender();
            use crate::toast::{push_for, Tone};
            match done {
                Ok((false, path)) => push_for(
                    &tr("backupSaved").replace("{path}", &path),
                    Tone::Success,
                    6000,
                ),
                Ok((true, skipped)) => {
                    let (msg, wait) = if skipped == "0" {
                        (tr("backupRestored"), 1200)
                    } else {
                        (tr("backupSkipped").replace("{n}", &skipped), 4000)
                    };
                    push_for(
                        &msg,
                        if skipped == "0" {
                            Tone::Success
                        } else {
                            Tone::Error
                        },
                        4000,
                    );
                    // shortcut: kolejka z kopii przegrywa z bieżącą, bo silnik zapisuje ją przy zamknięciu
                    slint::Timer::single_shot(
                        std::time::Duration::from_millis(wait),
                        crate::shell::restart,
                    );
                }
                Err(e) => push_for(&format!("{}: {e}", tr("backupFailed")), Tone::Error, 6000),
            }
        });
    });
}

/// „Graj wszędzie”: kod do wklejenia, połączone komputery i serwer pośredniczący, zawsze rozwinięte jak w webie.
fn handoff_rows() -> Vec<SetRow> {
    let st = zp::relay::status();
    let mut out = vec![SetRow {
        id: "handoff:join".into(),
        name: tr("handoffJoin").into(),
        kind: 5,
        value: JOIN_CODE.with(|c| c.borrow().clone()).into(),
        button: "ZH1-…".into(),
        button_2: tr("handoffJoinBtn").into(),
        sub: 1,
        first: true,
        ..Default::default()
    }];
    if st.group_on {
        let mut desc = st
            .group_server
            .map(|s| format!("{}: {s}\n", tr("relayServer")))
            .unwrap_or_default();
        if st.peers.is_empty() {
            desc.push_str(&tr("handoffNone"));
            desc.push('\n');
        }
        desc.push_str(&tr("handoffNewCodeDesc"));
        let peers: Vec<SetItem> = st
            .peers
            .iter()
            .map(|p| SetItem {
                title: p.name.as_str().into(),
                ..Default::default()
            })
            .collect();
        out.push(SetRow {
            id: "handoff:linked".into(),
            name: tr("handoffLinked").into(),
            desc: desc.into(),
            kind: 3,
            button: tr("handoffNewCode").into(),
            button_2: tr("handoffLeave").into(),
            items: ModelRc::new(VecModel::from(peers)),
            sub: 1,
            ..Default::default()
        });
    }
    out.push(SetRow {
        id: "handoff:server".into(),
        name: tr("relayServer").into(),
        desc: tr("relayServerDesc").into(),
        kind: 5,
        value: RELAY_SERVER
            .with(|s| s.borrow().clone())
            .unwrap_or(st.server)
            .into(),
        button: "https://ntfy.sh".into(),
        sub: 1,
        last: true,
        ..Default::default()
    });
    out
}

fn copy_code(code: Result<String, String>) {
    match code {
        Ok(c) => {
            copy(&c, "shareCardCopied");
        }
        Err(e) => crate::toast::push(&e, crate::toast::Tone::Error),
    }
    rerender();
}

fn handoff_join() {
    let code = JOIN_CODE.with(|c| c.borrow().trim().to_string());
    if code.is_empty() {
        return;
    }
    zp::rt::spawn(async move {
        let ok = zp::relay::group_join(code).await.is_ok();
        let _ = slint::invoke_from_event_loop(move || {
            if ok {
                JOIN_CODE.with(|c| c.borrow_mut().clear());
            } else {
                crate::toast::push(&tr("handoffBadCode"), crate::toast::Tone::Error);
            }
            rerender();
        });
    });
}

fn relay_server_save() {
    let Some(s) = RELAY_SERVER.with(|s| s.borrow_mut().take()) else {
        return;
    };
    if zp::relay::set_server(s).is_err() {
        crate::toast::push(&tr("relayServerBad"), crate::toast::Tone::Error);
    }
    rerender();
}

const LOCAL_FOLDERS: &str = "zenith_local_folders";

thread_local! {
    // postęp skanu z „local-scan” (przejrzane, wszystkie) i otwarte okno wyboru folderu
    static SCAN: std::cell::Cell<Option<(u64, u64)>> = const { std::cell::Cell::new(None) };
    static PICKING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    // systemowe okno folderu nie wstało, więc ścieżkę wpisuje się ręcznie
    static MANUAL: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn local_folders() -> Vec<String> {
    prefs::value(LOCAL_FOLDERS)
        .and_then(|s| serde_json::from_str::<Vec<serde_json::Value>>(&s).ok())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect()
}

/// Zapis listy i skan; Rust skanuje jeden zestaw naraz, więc zajęty skaner próbuje ponownie co sekundę.
fn save_folders(list: &[String]) {
    prefs::put(
        LOCAL_FOLDERS,
        &serde_json::Value::from(list.to_vec()).to_string(),
    );
    SCAN.set(Some((0, 0)));
    scan(list.to_vec());
}

fn scan(list: Vec<String>) {
    if let Err(e) = zp::local_scan(list.clone()) {
        if e.contains("already running") {
            slint::Timer::single_shot(std::time::Duration::from_secs(1), move || scan(list));
        } else {
            SCAN.set(None);
            crate::toast::push(&e, crate::toast::Tone::Error);
        }
    }
}

/// Zdarzenie „local-scan” z silnika: postęp albo koniec skanu.
pub fn on_scan(payload: &serde_json::Value) {
    let done = payload["done"].as_bool().unwrap_or(true);
    let n = |k: &str| payload[k].as_u64().unwrap_or(0);
    SCAN.set((!done).then(|| (n("seen"), n("total"))));
    if ST.with(|st| CATS[st.borrow().cat] == "library") {
        rerender();
    } else {
        with_window(refresh_local);
    }
    if done {
        crate::library::scanned();
    }
}

/// LocalFilesSetting nad „Na tym komputerze”: ten sam wiersz co w Ustawieniach.
pub fn show_local(w: &AppWindow, on: bool) {
    let row = if on { row_of("local-files") } else { None };
    let rows: Vec<SetRow> = row.into_iter().collect();
    w.global::<Settings>().set_local(ModelRc::new(VecModel::from(rows)));
}

fn refresh_local(w: &AppWindow) {
    let m = w.global::<Settings>().get_local();
    if let (Some(row), 1) = (row_of("local-files"), m.row_count()) {
        m.set_row_data(0, row);
    }
}

/// addLocalFolders: dopisuje foldery (np. upuszczone na okno) i skanuje; false, gdy wszystkie już były.
pub fn add_folders(paths: Vec<String>) -> bool {
    let mut list = local_folders();
    let had = list.len();
    for p in paths {
        if !list.contains(&p) {
            list.push(p);
        }
    }
    if list.len() == had {
        return false;
    }
    save_folders(&list);
    true
}

fn pick_folder() {
    PICKING.set(true);
    rerender();
    zp::rt::spawn_blocking(|| {
        // bez systemowego okna (np. Linux bez GTK) biblioteka panikuje zamiast oddać błąd
        let picked = std::panic::catch_unwind(zp::pick_folder_blocking);
        let _ = slint::invoke_from_event_loop(move || {
            PICKING.set(false);
            match picked {
                Ok(p) => add_folder(&p.unwrap_or_default()),
                Err(_) => {
                    MANUAL.with(|m| *m.borrow_mut() = Some(String::new()));
                    crate::toast::push(&tr("localPickFailed"), crate::toast::Tone::Error);
                }
            }
            rerender();
        });
    });
}

fn add_folder(path: &str) {
    if !path.trim().is_empty() {
        add_folders(vec![path.trim().to_string()]);
    }
}

fn hidden_tracks() -> Vec<serde_json::Value> {
    prefs::value(HIDDEN_TRACKS)
        .and_then(|s| serde_json::from_str::<Vec<serde_json::Value>>(&s).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|h| h["id"].is_string() && h["title"].is_string())
        .collect()
}

/// Przycisk „Przywróć” przy pozycji listy wiersza.
fn item(id: &str, i: usize) {
    if crate::keys::settings_item(id, i)
        || crate::colors::item(id, i)
        || crate::account::browser_item(id, i)
        || crate::account::channel_item(id, i)
        || crate::taste::item(id, i)
        || crate::eq::item(id, i)
    {
        return rerender();
    }
    match id {
        "hidden-tracks" => {
            let mut list = hidden_tracks();
            if i < list.len() {
                list.remove(i);
                prefs::put(HIDDEN_TRACKS, &serde_json::Value::from(list).to_string());
            }
        }
        "local-api" => {
            let Some(token) = API_TOKEN.with(|t| t.borrow().clone()) else {
                return;
            };
            match i {
                0 => copy(
                    &serde_json::json!({ "mcpServers": { "zenith": {
                    "type": "http",
                    "url": format!("{API_BASE}/mcp"),
                    "headers": { "Authorization": format!("Bearer {token}") },
                } } })
                    .to_string(),
                    "shareCardCopied",
                ),
                1 => copy(&token, "shareCardCopied"),
                // drugi przycisk wiersza z tokenem
                4 => match zp::local_api_new_token() {
                    Ok(t) => {
                        API_TOKEN.with(|a| *a.borrow_mut() = Some(t));
                        return rerender();
                    }
                    Err(e) => {
                        crate::toast::push(&crate::toast::error_text(&e), crate::toast::Tone::Error);
                        return;
                    }
                },
                _ => copy(
                    &zp::local_api_widget().unwrap_or_default(),
                    "shareCardCopied",
                ),
            };
            return;
        }
        "local-files" => {
            let mut list = local_folders();
            if i < list.len() {
                list.remove(i);
                save_folders(&list);
            }
        }
        "block-artists:list" => crate::blocklist::remove(i),
        "hidden-shelves" => {
            if let Some((key, _)) = crate::home::hidden_shelves().get(i) {
                crate::home::show_shelf(key);
            }
        }
        _ => return,
    }
    rerender();
}

/// settingHidden: wiersz, który teraz niczego by nie pokazał.
fn hidden(e: &Entry, signed_in: bool) -> bool {
    match e.id {
        "browser-session" => signed_in,
        "playlist-manager" | "music-taste" => !signed_in,
        "hidden-tracks" => !json_has("zenith_hidden_tracks"),
        "hidden-shelves" => !json_has("zenith_home_hidden"),
        _ => false,
    }
}

// --- szukanie (settingsSearch.ts) ---

fn words(s: &str) -> Vec<String> {
    // „ł” nie rozkłada się w NFKD, a „wylacznik” bez polskich liter ma znaleźć „Wyłącznik”
    let flat: String = s
        .to_lowercase()
        .replace('ł', "l")
        .nfkd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .collect();
    flat.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

struct SearchText {
    words: Vec<String>,
    joined: String,
}

fn search_text(texts: &[String]) -> SearchText {
    let all: Vec<Vec<String>> = texts.iter().map(|t| words(t)).collect();
    SearchText {
        joined: all.iter().map(|w| w.concat()).collect::<Vec<_>>().join(" "),
        words: all.into_iter().flatten().collect(),
    }
}

/// Każde słowo zapytania ma być początkiem słowa; dłuższe także środkiem, żeby „fade” znalazło „Crossfade”.
fn matches(text: &SearchText, q: &[String]) -> bool {
    // „ab loop” i „A-B loop” to to samo, choć dzielą się na inne słowa
    let whole = q.concat();
    if whole.chars().count() > 3 && text.joined.contains(&whole) {
        return true;
    }
    q.iter().all(|w| {
        text.words.iter().any(|x| x.starts_with(w.as_str()))
            || (w.chars().count() > 3 && text.joined.contains(w.as_str()))
    })
}

thread_local! {
    static INDEX: RefCell<Option<Vec<(SearchText, SearchText)>>> = const { RefCell::new(None) };
}

/// textMatches dla palety; zapytanie bez liter łacińskich nie ma słów, więc nie pasuje do niczego.
pub fn fits(query: &str, texts: &[String]) -> bool {
    let q = words(query);
    !q.is_empty() && matches(&search_text(texts), &q)
}

/// Ustawienia trafione w palecie: (id, nazwa, dział), trafienie w nazwę przed trafieniem w opcję.
pub fn palette_hits(query: &str) -> Vec<(&'static str, String, &'static str)> {
    let hits = find(query);
    let signed_in = zp::innertube::signed_in_native();
    let t = zp::i18n::current();
    let mut got: Vec<_> = SETTINGS
        .iter()
        .filter(|e| e.id != "user-plugins" && !hidden(e, signed_in))
        .filter_map(|e| hits.get(e.id).map(|inner| (*inner, e)))
        .collect();
    got.sort_by_key(|(inner, _)| *inner);
    got.into_iter().map(|(_, e)| (e.id, text_in(e, &t).0, e.cat)).collect()
}

/// Trafienie w opcji rozwija wiersz, bo inaczej nie widać, czemu jest na liście (true = w opcjach).
fn find(query: &str) -> HashMap<&'static str, bool> {
    let q = words(query);
    if q.is_empty() {
        return HashMap::new();
    }
    INDEX.with(|i| {
        let mut i = i.borrow_mut();
        let index = i.get_or_insert_with(|| {
            // bieżący i angielski: wszystkie 20 naraz to 5 MB i zacięcie przy pierwszej literze
            let texts = [zp::i18n::texts("en"), zp::i18n::current()];
            SETTINGS
                .iter()
                .map(|e| {
                    let title: Vec<String> = texts
                        .iter()
                        .flat_map(|t| {
                            let (n, d) = text_in(e, t);
                            [n, d]
                        })
                        .collect();
                    let mut all = title.clone();
                    for t in &texts {
                        all.extend(
                            e.options
                                .iter()
                                .filter_map(|k| t.find(k))
                                .map(str::to_string),
                        );
                    }
                    (search_text(&title), search_text(&all))
                })
                .collect()
        });
        SETTINGS
            .iter()
            .zip(index.iter())
            .filter_map(|(e, (title, all))| {
                if matches(title, &q) {
                    Some((e.id, false))
                } else if matches(all, &q) {
                    Some((e.id, true))
                } else {
                    None
                }
            })
            .collect()
    })
}

// --- stan i wiersze ---

#[derive(Default)]
struct St {
    cat: usize,
    query: String,
    filter: usize,
    open: HashSet<&'static str>,
    target: String,
    // cel już przewinięty: kolejne przeliczenia widoku nie ruszają listy ani nie mrugają wierszem
    revealed: bool,
    armed: bool,
    armed_timer: Option<slint::Timer>,
}

thread_local! {
    static ST: RefCell<St> = RefCell::new(St { cat: 0, ..St::default() });
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::new(slint::Weak::default());
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

pub(crate) fn cat_name(cat: &str) -> String {
    if cat == "plugins" {
        tr("plugins")
    } else {
        tr(&format!("settingsCat_{cat}"))
    }
}

fn entry(id: &str) -> Option<&'static Entry> {
    SETTINGS.iter().find(|e| e.id == id)
}

const THEMES: [(&str, &str); 3] = [
    ("dark", "themeDark"),
    ("light", "themeLight"),
    ("system", "themeSystem"),
];
const SKINS: [(&str, &str); 5] = [
    ("zenith", "Zenith"),
    ("coral", "Coral"),
    ("fjord", "Fjord"),
    ("pixel", "Pixel"),
    ("contrast", "skinContrast"),
];
const GLASS: [(&str, &str); 3] = [
    ("off", "glassOff"),
    ("mica", "Mica"),
    ("acrylic", "Acrylic"),
];

const START_PAGES: [(&str, &str); 4] = [
    ("auto", "startPageAuto"),
    ("home", "home"),
    ("explore", "explore"),
    ("library", "library"),
];
const QUALITIES: [(&str, &str); 4] = [
    ("auto", "regionAuto"),
    ("low", "qualityLow"),
    ("normal", "qualityNormal"),
    ("high", "qualityHigh"),
];
const ZOOMS: [f32; 6] = [0.8, 0.9, 1.0, 1.1, 1.25, 1.5];

/// Powiększenie z ustawień; main.rs podaje je backendowi przed utworzeniem okna.
pub fn saved_zoom() -> f32 {
    prefs::value("zenith_zoom")
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|z| ZOOMS.contains(z))
        .unwrap_or(1.0)
}

/// Okno zostaje tej samej wielkości, a treść układa się od nowa jak przy zoomie WebView.
pub fn set_zoom(w: &AppWindow, zoom: f32) {
    let system = w.window().scale_factor() / i_slint_backend_winit::zoom();
    i_slint_backend_winit::set_zoom(zoom);
    if zoom == 1.0 {
        prefs::clear("zenith_zoom");
    } else {
        prefs::put("zenith_zoom", &zoom.to_string());
    }
    let size = w.window().size();
    let scale = system * zoom;
    w.window()
        .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
            scale_factor: scale,
        });
    w.window()
        .dispatch_event(slint::platform::WindowEvent::Resized {
            size: size.to_logical(scale),
        });
}

/// zoomBy z Ctrl+= i Ctrl+-: następny stopień z listy, na końcach bez zmian.
pub fn zoom_by(w: &AppWindow, by: i32) {
    let i = ZOOMS.iter().position(|z| *z == saved_zoom()).unwrap_or(2) as i32 + by;
    if let Some(z) = usize::try_from(i).ok().and_then(|i| ZOOMS.get(i)) {
        set_zoom(w, *z);
    }
}

const PANEL_GAP: &str = "zenith_panel_gap";
const PANEL_GAPS: [u32; 5] = [0, 8, 16, 32, 48];

fn panel_gap() -> u32 {
    prefs::value(PANEL_GAP)
        .and_then(|v| v.parse().ok())
        .filter(|v| PANEL_GAPS.contains(v))
        .unwrap_or(0)
}

/// --panel-gap: ukryty panel KDE albo pasek zadań wysuwa się po dotknięciu krawędzi i zasłania przyciski.
pub fn apply_panel_gap(w: &AppWindow) {
    w.set_panel_gap(panel_gap() as f32);
}

/// AppIconSetting: obraz z dysku wpisany w kwadrat 128 px jak iconFrom, zapisany jako PNG w ustawieniach.
fn pick_icon() {
    PICKING.set(true);
    rerender();
    zp::rt::spawn_blocking(|| {
        let picked = zp::pick_file_blocking(
            &tr("appIcon"),
            &["png", "jpg", "jpeg", "webp", "gif", "bmp", "ico"],
        );
        let made = picked.map(|p| crate::app_icon::from_file(&p));
        let _ = slint::invoke_from_event_loop(move || {
            PICKING.set(false);
            match made {
                Some(Ok(url)) => {
                    prefs::put("zenith_app_icon", &url);
                    with_window(crate::app_icon::apply);
                }
                Some(Err(e)) => {
                    zp::diag::warn(format!("[native] ikona: {e}"));
                    crate::toast::push(&tr("appIconBad"), crate::toast::Tone::Error);
                }
                None => {}
            }
            rerender();
        });
    });
}

/// Wiersz jakości: zwykła sieć, taryfowa albo pobieranie (KEYS z audio/quality.ts).
fn quality_key(id: &str) -> Option<&'static str> {
    match id {
        "audio-quality" => Some("zenith_quality"),
        "audio-quality:metered" => Some("zenith_quality_metered"),
        "audio-quality:file" => Some("zenith_quality_file"),
        _ => None,
    }
}

/// Opcje listy: (wartość, podpis) i wybrana wartość.
fn select_of(id: &str) -> Option<(Vec<(String, String)>, String)> {
    let label = |s: &str| {
        if s.chars().next().is_some_and(char::is_uppercase) {
            s.to_string()
        } else {
            tr(s)
        }
    };
    let list = |opts: &[(&str, &str)]| {
        opts.iter()
            .map(|(v, l)| (v.to_string(), label(l)))
            .collect::<Vec<_>>()
    };
    Some(match id {
        "language" => (
            zp::i18n::languages()
                .map(|(c, n)| (c.to_string(), n.to_string()))
                .collect(),
            zp::innertube::native_lang(),
        ),
        "theme" => (
            list(&THEMES),
            prefs::value("zenith_theme")
                .filter(|v| v == "light" || v == "system")
                .unwrap_or("dark".into()),
        ),
        "skin" => (
            list(&SKINS),
            prefs::value("zenith_skin")
                .filter(|v| SKINS.iter().any(|s| s.0 == v))
                .unwrap_or("zenith".into()),
        ),
        "window-glass" => (
            list(&GLASS),
            prefs::value("zenith_glass")
                .filter(|v| v == "mica" || v == "acrylic")
                .unwrap_or("off".into()),
        ),
        "region" => {
            let lang = zp::innertube::native_lang();
            let mut names: Vec<(String, String)> = zp::content_regions()
                .into_iter()
                .map(|c| (c.to_string(), crate::icu::country(c, &lang)))
                .collect();
            crate::icu::sort(&lang, &mut names);
            names.insert(0, (String::new(), tr("regionAuto")));
            (names, prefs::value("zenith_region").unwrap_or_default())
        }
        "audio-output" => output_options(),
        "lastfm-scrobbler:service" => return crate::scrobblers::select_of(id),
        "karaoke:model" | "karaoke:limit" => return crate::vocals::select_of(id),
        "equalizer:preset" => crate::eq::presets(),
        "logs:level" => crate::logs::select_of(),
        "start-page" => (
            list(&START_PAGES),
            prefs::value("zenith_start_page")
                .filter(|v| START_PAGES.iter().any(|p| p.0 == v))
                .unwrap_or("auto".into()),
        ),
        "panel-gap" => (
            PANEL_GAPS
                .iter()
                .map(|px| {
                    let label = if *px == 0 {
                        tr("panelGapNone")
                    } else {
                        format!("{px} px")
                    };
                    (px.to_string(), label)
                })
                .collect(),
            panel_gap().to_string(),
        ),
        "zoom" => (
            ZOOMS
                .iter()
                .map(|z| (z.to_string(), format!("{}%", (z * 100.0).round())))
                .collect(),
            saved_zoom().to_string(),
        ),
        _ => {
            if let Some(found) = crate::plugin_opts::select_of(id) {
                return Some(found);
            }
            let key = quality_key(id)?;
            (
                list(&QUALITIES),
                prefs::value(key)
                    .filter(|v| QUALITIES.iter().any(|q| q.0 == v))
                    .unwrap_or("auto".into()),
            )
        }
    })
}

fn chosen(id: &str) -> Option<String> {
    let (opts, cur) = select_of(id)?;
    opts.into_iter()
        .find(|o| o.0 == cur)
        .or_else(|| select_of(id)?.0.into_iter().next())
        .map(|o| o.1)
}

/// readFont: nazwa idzie do arkusza, więc bez znaków, które zamykałyby napis.
fn clean_font(s: &str) -> String {
    let f: String = s
        .chars()
        .filter(|c| c.is_alphanumeric() || " .+&_-".contains(*c))
        .collect();
    f.trim().chars().take(80).collect()
}

thread_local! {
    static FONTS: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

/// fontMissing pod polem czcionki; pusta lista systemowa znaczy tylko, że nie ma z czym porównać.
fn font_note(name: &str) -> SharedString {
    let missing = !name.is_empty()
        && FONTS.with(|f| {
            let mut f = f.borrow_mut();
            let have = f.get_or_insert_with(zp::system_fonts);
            !have.is_empty() && !have.iter().any(|h| h.to_lowercase() == name.to_lowercase())
        });
    if missing {
        tr("fontMissing").into()
    } else {
        SharedString::new()
    }
}

const OFFSET_MIN: i32 = -3000;
const OFFSET_STEP: i32 = 50;

fn offset() -> i32 {
    prefs::value("zenith_lyrics_sync_offset_ms")
        .and_then(|v| v.parse::<f64>().ok())
        .map_or(0, |v| v.round() as i32)
        .clamp(OFFSET_MIN, -OFFSET_MIN)
}

fn own_row(e: &Entry, r: &mut SetRow) {
    if let Some(v) = chosen(e.id) {
        r.kind = 2;
        r.value = v.into();
        return;
    }
    match e.id {
        "google-account" => crate::account::fill(r),
        "remember-login" => crate::account::fill_remember(r),
        "browser-session" => crate::account::fill_browser(r),
        "font" => {
            r.kind = 5;
            r.value = prefs::value("zenith_font")
                .map(|f| clean_font(&f))
                .unwrap_or_default()
                .into();
            r.button = tr("fontDefault").into();
            r.note = font_note(&r.value);
        }
        "balance" => {
            let v = crate::sound::balance();
            let side = match v {
                0 => "",
                v if v < 0 => " L",
                _ => " R",
            };
            r.kind = 4;
            r.steps = 41;
            r.step = (v + 100) / 5;
            r.value = format!("{}%{side}", v.abs()).into();
        }
        "lyrics-offset" => {
            let ms = offset();
            r.kind = 4;
            r.steps = -OFFSET_MIN * 2 / OFFSET_STEP + 1;
            r.step = (ms - OFFSET_MIN) / OFFSET_STEP;
            r.value = format!("{}{ms} ms", if ms > 0 { "+" } else { "" }).into();
        }
        "updates" => crate::update::fill(r),
        "hidden-tracks" => {
            let restore = tr("hiddenShelvesRestore");
            let items: Vec<SetItem> = hidden_tracks()
                .iter()
                .map(|h| {
                    let (title, artist) = (
                        h["title"].as_str().unwrap_or(""),
                        h["artist"].as_str().unwrap_or(""),
                    );
                    let place = h["inTitle"].as_str().or(h["in"].as_str());
                    SetItem {
                        title: if artist.is_empty() {
                            title.into()
                        } else {
                            format!("{artist} – {title}").into()
                        },
                        note: place
                            .map(|p| tr("hiddenTracksIn").replace("{name}", p))
                            .unwrap_or_default()
                            .into(),
                        button: restore.as_str().into(),
                        ..SetItem::default()
                    }
                })
                .collect();
            r.items = ModelRc::new(VecModel::from(items));
        }
        "local-files" => {
            let folders = local_folders();
            // liczby są po skanie, a każdy krok postępu nie liczy wszystkich plików od nowa
            let (line, counts) = match SCAN.get() {
                Some((seen, total)) => {
                    let line = tr("localScanning").replace("{seen}", &seen.to_string());
                    (line.replace("{total}", &total.to_string()), Vec::new())
                }
                None => {
                    let status = zp::local_status(folders.clone());
                    let mut line = tr("localCount").replace("{n}", &status.count.to_string());
                    if status.skipped > 0 {
                        line += "\n";
                        line += &tr("localSkipped").replace("{n}", &status.skipped.to_string());
                    }
                    (line, status.folders)
                }
            };
            r.desc = format!("{}\n{line}", r.desc).into();
            let remove = tr("localRemove");
            let items: Vec<SetItem> = folders
                .iter()
                .enumerate()
                .map(|(i, f)| SetItem {
                    title: f.as_str().into(),
                    note: match counts.get(i) {
                        Some(n) => tr("localFolderCount").replace("{n}", &n.to_string()).into(),
                        None => "".into(),
                    },
                    button: remove.as_str().into(),
                    ..SetItem::default()
                })
                .collect();
            r.items = ModelRc::new(VecModel::from(items));
            r.kind = 3;
            r.button = tr("localAdd").into();
            r.disabled = PICKING.get();
            if let Some(path) = MANUAL.with(|m| m.borrow().clone()) {
                (r.kind, r.wide) = (5, true);
                r.value = path.into();
                r.button_2 = std::mem::replace(&mut r.button, tr("localPathPlaceholder").into());
            }
        }
        "proxy" => PROXY.with(|p| {
            let mut p = p.borrow_mut();
            if p.saved.is_none() {
                match zp::proxy_get() {
                    Ok(a) => p.saved = Some(a),
                    Err(e) => p.error = proxy_error(&e),
                }
            }
            let saved = p.saved.clone().unwrap_or_default();
            r.kind = 5;
            r.value = p.draft.clone().unwrap_or(saved).into();
            r.button = "socks5://127.0.0.1:1080".into();
            let restart = p.note == Some("proxyRestart");
            r.button_2 = tr(if restart {
                "updateRestart"
            } else {
                "proxySave"
            })
            .into();
            r.disabled = p.note == Some("proxyChecking");
            let mut desc = r.desc.to_string();
            if cfg!(target_os = "macos") {
                desc = format!("{desc}\n{}", tr("proxyMac"));
            }
            if let Some(n) = p.note {
                desc = format!("{desc}\n{}", tr(n));
            }
            if !p.error.is_empty() {
                desc = format!("{desc}\n{}", p.error);
            }
            r.desc = desc.into();
        }),
        "local-api" => {
            r.kind = 1;
            r.on = prefs::value(LOCAL_API).as_deref() == Some("1");
            if let Some(token) = API_TOKEN.with(|t| t.borrow().clone()).filter(|_| r.on) {
                r.desc = format!("{}\n{API_BASE}\n{}", r.desc, tr("apiHint")).into();
                let masked = format!("Authorization: Bearer {}…", &token[..token.len().min(6)]);
                let items = [
                    (format!("{API_BASE}/mcp"), "", "apiCopyMcp"),
                    (masked, "apiNewToken", "apiCopyToken"),
                    (format!("{API_BASE}/widget"), "", "apiCopyWidget"),
                ]
                .map(|(title, extra, button)| SetItem {
                    title: title.into(),
                    note: "".into(),
                    button: tr(button).into(),
                    button_2: if extra.is_empty() { String::new() } else { tr(extra) }.into(),
                    ..SetItem::default()
                });
                r.items = ModelRc::new(VecModel::from(items.to_vec()));
            }
        }
        "hidden-shelves" => {
            let restore = tr("hiddenShelvesRestore");
            let items: Vec<SetItem> = crate::home::hidden_shelves()
                .into_iter()
                .map(|(_, title)| SetItem {
                    title: title.into(),
                    note: "".into(),
                    button: restore.as_str().into(),
                    ..SetItem::default()
                })
                .collect();
            r.desc = "".into();
            r.items = ModelRc::new(VecModel::from(items));
        }
        "autostart" => {
            r.kind = 1;
            r.on = zp::autostart_get().enabled;
        }
        "auto-update" if !zp::updater::can_install() => {
            r.unavailable = true;
            r.desc = tr("autoUpdateNotHere").into();
        }
        "auto-update" => {
            r.kind = 1;
            r.on = prefs::value("zenith_auto_update_install").as_deref() != Some("0");
        }
        "app-icon" => {
            r.kind = 3;
            r.button = tr("appIconPick").into();
            if let Some(img) = crate::app_icon::custom(Some(32)) {
                r.icon = img;
                r.button_2 = tr("appIconReset").into();
            }
            r.disabled = PICKING.get();
        }
        "releases" => (r.kind, r.button) = (3, tr("openRelease").into()),
        "playlist-manager" | "move-music" => (r.kind, r.button) = (3, tr("openAction").into()),
        "community" => (r.kind, r.button) = (3, tr("communityJoin").into()),
        "support" => (r.kind, r.button) = (3, tr("supportAppBtn").into()),
        "logs" => {
            r.kind = 3;
            r.button = tr("logsCopy").into();
            let key = crate::keys::first("nerd-stats");
            let hint = if key.is_empty() {
                tr("nerdStats")
            } else {
                format!("{} ({key})", tr("nerdStats"))
            };
            r.desc = format!("{}\n{hint}: {}", r.desc, tr("nerdStatsHint")).into();
        }
        "backup" => {
            r.kind = 3;
            r.button_2 = tr("backupExport").into();
            r.button = tr("backupImport").into();
            r.disabled = BUSY.get();
        }
        "handoff" => {
            r.kind = 3;
            r.button = tr("handoffCopy").into();
        }
        "report" => (r.kind, r.button) = (3, tr("reportButton").into()),
        "replay-onboarding" => (r.kind, r.button) = (3, tr("onbTourCta").into()),
        "license" => {
            r.kind = 3;
            r.button = tr("licenseRead").into();
            r.button_2 = tr("licenseView").into();
        }
        _ => {}
    }
}

/// Wpis z kilkoma wierszami (QualitySettings: sieć taryfowa tylko wtedy, gdy system ją rozpoznaje).
fn rows(e: &'static Entry, open_options: bool, target: &str) -> Vec<SetRow> {
    let mut all = vec![row(e, open_options, target)];
    if e.id == "logs" {
        all[0].button_2 = tr(if open_options { "logsHide" } else { "logsShow" }).into();
        if open_options {
            all.extend(crate::logs::rows());
        }
    }
    if all[0].open && !all[0].unavailable {
        if e.id == "equalizer" {
            all.extend(crate::eq::rows());
        } else if e.id == "block-artists" {
            all.extend(crate::blocklist::rows());
        } else if e.id == "play-history" {
            all.extend(crate::history::rows());
        } else if e.id == "keyboard-shortcuts" {
            all.extend(crate::keys::rows());
        } else if e.id == "global-hotkeys" {
            all.extend(crate::hotkeys::rows());
        } else if e.id == "remote-control" {
            all.extend(crate::remote::rows());
        } else if e.id == "listening-room" {
            all.extend(crate::room::rows());
        } else if e.id == "lyrics-sources" {
            all.extend(crate::lyricsrc::rows());
        } else if e.id == "karaoke" {
            all.extend(crate::vocals::rows());
        } else if e.id == "music-taste" {
            all.extend(crate::taste::rows());
        } else if e.id == "google-account" {
            all.extend(crate::account::rows());
        } else if e.id == "colors" {
            all.extend(crate::colors::rows());
        } else if let Some(rows) = crate::scrobblers::rows(e.id) {
            all.extend(rows);
        } else {
            all.extend(crate::plugin_opts::rows(e.id));
        }
    }
    if e.id == "audio-quality" && !all[0].unavailable {
        let sub = |id: &str, name: &str, desc: String| {
            let (opts, cur) = select_of(id).unwrap_or_default();
            SetRow {
                id: id.into(),
                name: tr(name).into(),
                desc: desc.into(),
                kind: 2,
                value: opts
                    .into_iter()
                    .find(|o| o.0 == cur)
                    .map(|o| o.1)
                    .unwrap_or_default()
                    .into(),
                ..SetRow::default()
            }
        };
        if let Some(now) = zp::network_metered() {
            let extra = if now {
                format!(" {}", tr("audioQualityMeteredNow"))
            } else {
                String::new()
            };
            all.push(sub(
                "audio-quality:metered",
                "audioQualityMetered",
                tr("audioQualityMeteredDesc") + &extra,
            ));
        }
        all.push(sub(
            "audio-quality:file",
            "audioQualityFile",
            tr("audioQualityFileDesc"),
        ));
    }
    if e.id == "handoff" {
        all.extend(handoff_rows());
    }
    if e.id == "autostart" && crate::tray::ready() {
        let s = zp::autostart_get();
        if s.enabled {
            all.push(SetRow {
                id: "autostart:min".into(),
                name: tr("autostartMinimized").into(),
                desc: tr("autostartMinimizedDesc").into(),
                kind: 1,
                on: s.minimized,
                ..SetRow::default()
            });
        }
    }
    if e.id == "audio-output" && !all[0].unavailable {
        let toggle = |id: &str, name: &str, key: &str| SetRow {
            id: id.into(),
            name: tr(name).into(),
            desc: tr(&format!("{name}Desc")).into(),
            kind: 1,
            on: crate::sound::flag(key, false),
            ..SetRow::default()
        };
        all.push(toggle(
            "audio-output:loss",
            "audioPauseOnLoss",
            crate::sound::PAUSE_ON_LOSS,
        ));
        // shortcut: bit-perfect tylko przez WASAPI, jak exclusiveAvailable w webie
        if cfg!(windows) {
            all.push(toggle(
                "audio-output:exclusive",
                "audioExclusive",
                crate::sound::EXCLUSIVE,
            ));
        }
    }
    all
}

thread_local! {
    // wyliczenie urządzeń trwa, więc lista żyje do następnego otwarcia ustawień
    static DEVICES: RefCell<Option<Vec<(String, String)>>> = const { RefCell::new(None) };
}

/// Odłączone urządzenie zostaje na liście z dopiskiem, żeby zapisany wybór nie znikał po cichu.
fn output_options() -> (Vec<(String, String)>, String) {
    let list = DEVICES.with(|d| {
        d.borrow_mut()
            .get_or_insert_with(zp::native_audio::zaudio_output_devices)
            .clone()
    });
    let cur = prefs::value(crate::sound::OUTPUT).unwrap_or_default();
    let missing = !cur.is_empty() && !list.iter().any(|(id, _)| *id == cur);
    let mut opts = vec![(String::new(), tr("audioOutputSystem"))];
    opts.extend(list);
    if missing {
        let name = cur.strip_prefix("sink:").unwrap_or(&cur);
        opts.push((
            cur.clone(),
            format!("{name} ({})", tr("audioOutputMissing")),
        ));
    }
    (opts, cur)
}

fn row(e: &'static Entry, open_options: bool, target: &str) -> SetRow {
    let (name, desc) = text_in(e, &zp::i18n::current());
    let reason = unavailable(e);
    let mut r = SetRow {
        id: e.id.into(),
        name: name.into(),
        desc: if reason.is_empty() {
            desc.into()
        } else {
            reason.clone().into()
        },
        unavailable: !reason.is_empty(),
        target: e.id == target,
        ..SetRow::default()
    };
    if r.unavailable {
        return r;
    }
    match e.kind {
        Kind::Flag(key, on) => {
            r.kind = 1;
            r.on = crate::sound::flag(key, on);
        }
        Kind::Plugin => {
            let p = plugin(e.id);
            if let Some(p) = p.filter(|p| !p.extra.is_empty()) {
                r.tag = tr(&format!("pluginCat_{}", p.extra)).into();
            }
            if p.is_some_and(|p| p.always) {
                r.kind = 6;
                r.value = tr("settingAlwaysOn").into();
            } else {
                r.kind = 1;
                r.on = picked(e.id);
            }
        }
        Kind::Own => own_row(e, &mut r),
    }
    if r.on && matches!(e.id, "track-notify" | "release-notify") && NOTIFY_OFF.load(Ordering::Relaxed) {
        r.note = tr("notifyBlocked").into();
    }
    r.options =
        crate::plugin_opts::has(e.id)
            || crate::scrobblers::has(e.id)
            || matches!(
                e.id,
                "equalizer"
                    | "block-artists"
                    | "play-history"
                    | "keyboard-shortcuts"
                    | "global-hotkeys"
                    | "remote-control"
                    | "listening-room"
                    | "lyrics-sources"
                    | "karaoke"
                    | "colors"
                    | "music-taste"
            )
            || (e.id == "google-account" && crate::account::has_panel());
    r.open = r.options && open_options;
    r
}

fn rows_model(rows: Vec<SetRow>) -> ModelRc<SetRow> {
    ModelRc::new(VecModel::from(rows))
}

/// Przelicza cały widok z bieżącego działu, szukania i filtra.
fn render(w: &AppWindow) {
    LIVE.with(|l| l.borrow_mut().values_mut().for_each(|p| p.0 = false));
    let s = w.global::<Settings>();
    let signed_in = zp::innertube::signed_in_native();
    let (cat, query, filter, target, open, revealed) = ST.with(|st| {
        let st = st.borrow();
        (
            st.cat,
            st.query.trim().to_string(),
            st.filter,
            st.target.clone(),
            st.open.clone(),
            st.revealed,
        )
    });
    let found = if revealed { "" } else { &target };
    let opened = |e: &Entry| e.id == target || open.contains(e.id);
    s.set_cats(ModelRc::new(VecModel::from(
        CATS.iter()
            .map(|c| SharedString::from(cat_name(c)))
            .collect::<Vec<_>>(),
    )));
    s.set_placeholder(tr("settingsSearch").into());
    let groups: Vec<SetGroup> = if !query.is_empty() {
        let hits = find(&query);
        s.set_cat(-1);
        s.set_intro("".into());
        s.set_filters(ModelRc::default());
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let groups: Vec<SetGroup> = CATS
            .iter()
            .filter_map(|cat| {
                let mut rows: Vec<SetRow> = SETTINGS
                    .iter()
                    .filter(|e| e.cat == *cat && e.id != "user-plugins" && !hidden(e, signed_in))
                    .filter_map(|e| hits.get(e.id).map(|o| rows(e, *o || opened(e), "")))
                    .flatten()
                    .collect();
                if *cat == "plugins" {
                    rows.extend(crate::user_plugins::find(&words));
                }
                (!rows.is_empty()).then(|| SetGroup {
                    cat: (*cat).into(),
                    title: cat_name(cat).into(),
                    rows: rows_model(rows),
                })
            })
            .collect();
        let empty = if groups.is_empty() {
            tr("settingsNoMatch").replace("{q}", &query)
        } else {
            String::new()
        };
        s.set_empty(empty.into());
        groups
    } else {
        let name = CATS[cat];
        s.set_cat(cat as i32);
        s.set_title(cat_name(name).into());
        s.set_can_restore(name != "about");
        s.set_empty("".into());
        if name == "plugins" {
            s.set_intro(tr("pluginsIntro").into());
            let filters = [
                "pluginFilterAll",
                "pluginFilterOn",
                "pluginCat_sound",
                "pluginCat_control",
                "pluginCat_integrations",
            ];
            s.set_filters(ModelRc::new(VecModel::from(
                filters
                    .iter()
                    .map(|k| SharedString::from(tr(k)))
                    .collect::<Vec<_>>(),
            )));
            s.set_filter(filter as i32);
            let want = ["", "", "sound", "control", "integrations"][filter];
            let extras: Vec<SetRow> = SETTINGS
                .iter()
                .filter(|e| e.cat == "plugins" && e.id != "user-plugins")
                .filter(|e| match filter {
                    0 => true,
                    1 => picked(e.id),
                    _ => plugin(e.id).is_some_and(|p| p.extra == want),
                })
                .flat_map(|e| rows(e, opened(e), found))
                .collect();
            let mut groups = Vec::new();
            if !extras.is_empty() {
                groups.push(SetGroup {
                    cat: "plugins".into(),
                    title: "".into(),
                    rows: rows_model(extras),
                });
            }
            if filter < 2 {
                let header = entry("user-plugins").map(|e| row(e, false, found));
                let user = crate::user_plugins::rows(header, filter == 1);
                if !user.is_empty() {
                    groups.push(SetGroup {
                        cat: "plugins".into(),
                        title: "".into(),
                        rows: rows_model(user),
                    });
                }
            }
            groups
        } else {
            s.set_intro("".into());
            s.set_filters(ModelRc::default());
            let rows: Vec<SetRow> = SETTINGS
                .iter()
                .filter(|e| e.cat == name && !hidden(e, signed_in))
                .flat_map(|e| rows(e, opened(e), found))
                .collect();
            vec![SetGroup {
                cat: name.into(),
                title: "".into(),
                rows: rows_model(rows),
            }]
        }
    };
    s.set_groups(ModelRc::new(VecModel::from(groups)));
}

fn rerender() {
    with_window(render);
    with_window(refresh_local);
    crate::onboarding::refresh();
}

/// Wiersz wpisu `id` taki, jaki pokazują Ustawienia (ekran startowy bierze z niego nazwę, opis i stan).
pub fn row_of(id: &str) -> Option<SetRow> {
    entry(id).map(|e| row(e, false, ""))
}

pub fn toggle_entry(id: &str) {
    toggle(id);
}

pub fn open_select(w: &AppWindow, id: &str, anchor: [f32; 4]) {
    select(w, id, anchor);
}

pub fn refresh() {
    rerender();
}

pub fn window() -> Option<AppWindow> {
    WINDOW.with(|w| w.borrow().upgrade())
}

thread_local! {
    // panele, które same się odświeżają: czy były na ostatnio narysowanej stronie i ich zegary
    static LIVE: RefCell<HashMap<&'static str, (bool, slint::Timer)>> = RefCell::default();
}

/// `tick` co `ms`, dopóki panel wołający to przy rysowaniu jest na ekranie; potem zegar sam staje.
pub fn while_open(id: &'static str, ms: u64, tick: fn()) {
    let live = move || LIVE.with(|l| l.borrow().get(id).is_some_and(|p| p.0));
    LIVE.with(|l| {
        let mut l = l.borrow_mut();
        let (on, timer) = l.entry(id).or_default();
        *on = true;
        if timer.running() {
            return;
        }
        timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(ms), move || {
            if live() && showing() && crate::engine::visible() {
                tick();
            } else {
                LIVE.with(|l| l.borrow().get(id).inspect(|p| p.1.stop()).is_some());
            }
        });
    });
}

fn showing() -> bool {
    window().is_some_and(|w| w.global::<crate::ui::Nav>().get_tab() == "settings")
}

/// Okno wraca z zasobnika, gdzie zegary paneli stały.
pub fn resume() {
    if showing() {
        rerender();
    }
}

/// Zmienia wiersz w miejscu, więc pole tekstowe nie traci kursora jak przy rerender().
pub fn patch(id: &str, change: impl Fn(&mut SetRow)) {
    with_window(|w| {
        for g in w.global::<Settings>().get_groups().iter() {
            for (i, mut r) in g.rows.iter().enumerate() {
                if r.id == id {
                    change(&mut r);
                    g.rows.set_row_data(i, r);
                }
            }
        }
    });
}

pub fn scale() -> f32 {
    let mut f = 1.0;
    with_window(|w| f = w.window().scale_factor());
    f
}

/// Panel opcji `id` jest rozwinięty.
pub fn is_open(id: &str) -> bool {
    ST.with(|st| st.borrow().open.contains(id))
}

// powiadomienia wyłączone w systemie; pytanie idzie obok, bo Windows potrafi odpowiadać kilkadziesiąt ms
static NOTIFY_OFF: AtomicBool = AtomicBool::new(false);

fn check_notify() {
    zp::rt::spawn_blocking(|| {
        let off = zp::song_notify_blocked();
        if NOTIFY_OFF.swap(off, Ordering::Relaxed) != off {
            let _ = slint::invoke_from_event_loop(refresh);
        }
    });
}

/// Otwiera dział: „settings” bierze ostatni zwykły dział, „plugins” Wtyczki, „settings:cat:id” prowadzi do wiersza.
pub fn open(w: &AppWindow, tab: &str, arg: &str) {
    let (cat, id) = arg.split_once(':').unwrap_or((arg, ""));
    DEVICES.with(|d| d.borrow_mut().take());
    FONTS.with(|f| f.borrow_mut().take());
    MANUAL.with(|m| m.borrow_mut().take());
    crate::plugin_opts::forget_files();
    crate::linux_notes::forget();
    check_notify();
    PROXY.with(|p| {
        let mut p = p.borrow_mut();
        if p.note != Some("proxyChecking") {
            *p = ProxyUi::default();
        }
    });
    ST.with(|st| {
        let mut st = st.borrow_mut();
        if tab == "plugins" {
            st.cat = CATS.len() - 1;
        } else if let Some(i) = CATS.iter().position(|c| *c == cat) {
            st.cat = i;
        } else if CATS[st.cat] == "plugins" {
            st.cat = 0;
        }
        st.query.clear();
        st.target = id.to_string();
        st.revealed = false;
        disarm(&mut st);
    });
    w.global::<Settings>().set_query("".into());
    render(w);
}

fn disarm(st: &mut St) {
    st.armed = false;
    st.armed_timer = None;
}

fn pick(i: usize) {
    ST.with(|st| {
        let mut st = st.borrow_mut();
        st.cat = i.min(CATS.len() - 1);
        st.query.clear();
        st.target.clear();
        disarm(&mut st);
    });
    with_window(|w| {
        let s = w.global::<Settings>();
        s.set_query("".into());
        s.set_armed(false);
        let nav = w.global::<crate::ui::Nav>();
        nav.set_settings_cat(CATS[i.min(CATS.len() - 1)].into());
        render(w);
    });
}

/// Zmiana, po której silnik albo wygląd muszą się dowiedzieć o nowej wartości.
fn applied(id: &str) {
    match id {
        "audio-output" => crate::sound::output(),
        "beta-updates" => crate::update::channel_changed(),
        "theme" | "skin" | "window-glass" | "font" | "colors" | "ambient-glow" => {
            #[cfg(windows)]
            if matches!(id, "theme" | "window-glass") {
                with_window(crate::chrome::refresh);
            }
            crate::appearance::repaint()
        }
        "night-mode"
        | "mono-audio"
        | "balance"
        | "skip-silence"
        | "trim-tails"
        | "loudness-normalization"
        | "crossfade"
        | "gapless"
        | "lastfm-scrobbler"
        | "listenbrainz-scrobbler"
        | "ytm-history"
        | "webhook"
        | "play-history"
        | "sponsorblock"
        | "fade-on-pause"
        | "smooth-volume"
        | "duck-on-voice"
        | "dualsense-pad"
        | "discord-rpc" => crate::sound::apply(),
        "zenith-links" => crate::notices::register_links(),
        "discover" => crate::home::load(),
        "window-title" => crate::player::poke(),
        "autoplay" => {
            crate::queue::set_autoplay(crate::sound::flag("zenith_autoplay_similar", true))
        }
        "global-hotkeys" => crate::hotkeys::reinstall(),
        "mini-player" => crate::mini::sync(),
        "lyrics-overlay" | "second-screen-lyrics" => crate::overlay::sync(),
        "remote-control" => crate::remote::applied(),
        "skip-ai-music" if plugin_on(id) => {
            zp::rt::spawn(async {
                zp::filters::ai_refresh(false).await;
                let _ = slint::invoke_from_event_loop(rerender);
            });
        }
        _ => {}
    }
}

fn autostart(on: bool, minimized: bool) {
    if let Err(e) = zp::autostart_set(on, minimized) {
        zp::diag::warn(format!("[native] autostart: {e}"));
        // macOS uruchamia aplikację z Pobranych z losowej ścieżki, która znika po restarcie
        if e == "translocated" {
            crate::toast::push_for(&tr("autostartMoveApp"), crate::toast::Tone::Error, 8000);
        }
    }
}

fn toggle(id: &str) {
    if crate::user_plugins::toggle(id) {
        return;
    }
    let key = match id {
        "audio-output:loss" => Some(crate::sound::PAUSE_ON_LOSS),
        "audio-output:exclusive" => Some(crate::sound::EXCLUSIVE),
        _ => None,
    };
    if id == "autostart:min" {
        autostart(true, !zp::autostart_get().minimized);
        return rerender();
    }
    if let Some(key) = key {
        if crate::sound::flag(key, false) {
            prefs::clear(key);
        } else {
            prefs::put(key, "1");
        }
        crate::sound::output();
        return rerender();
    }
    if let Some(entry) = crate::plugin_opts::toggle(id) {
        applied(entry);
        return rerender();
    }
    if crate::scrobblers::toggle(id)
        || crate::remote::toggle(id)
        || crate::lyricsrc::toggle(id)
        || crate::vocals::toggle(id)
        || crate::account::toggle(id)
    {
        return rerender();
    }
    let Some(e) = entry(id) else { return };
    match e.kind {
        Kind::Flag(key, on) => {
            let now = crate::sound::flag(key, on);
            prefs::put(key, if now { "0" } else { "1" });
        }
        Kind::Plugin => {
            let on = !picked(id);
            set_plugin(id, on);
            if on && crate::plugin_opts::NEEDS_SETUP.contains(&e.id) {
                ST.with(|st| st.borrow_mut().open.insert(e.id));
            }
        }
        Kind::Own => match id {
            "autostart" => {
                let was = zp::autostart_get();
                autostart(!was.enabled, was.minimized);
            }
            "local-api" => {
                if prefs::value(LOCAL_API).as_deref() == Some("1") {
                    prefs::put(LOCAL_API, "0");
                    API_TOKEN.with(|t| *t.borrow_mut() = None);
                    zp::local_api_stop();
                } else {
                    prefs::put(LOCAL_API, "1");
                    start_local_api();
                }
            }
            "auto-update" => {
                let on = prefs::value("zenith_auto_update_install").as_deref() != Some("0");
                prefs::put("zenith_auto_update_install", if on { "0" } else { "1" });
            }
            _ => return,
        },
    }
    applied(id);
    rerender();
}

/// Strona, od której układa się okno: arabski jest jedynym językiem pisanym od prawej.
pub fn apply_side() {
    i_slint_core::set_mirrored(zp::innertube::native_lang() == "ar");
}

fn choose(id: &str, value: &str) {
    match id {
        "language" => {
            prefs::put("zenith_lang", value);
            zp::i18n::reload();
            apply_side();
            INDEX.with(|i| i.borrow_mut().take());
            with_window(|w| {
                let t = w.global::<Tr>();
                t.set_rev(t.get_rev() + 1);
                w.global::<crate::ui::Theme>().set_rtl(i_slint_core::mirrored());
            });
            crate::mini::texts_changed();
            crate::overlay::texts_changed();
            crate::tray::texts_changed();
            crate::topbar::refresh();
        }
        "theme" => prefs::put("zenith_theme", value),
        "skin" if value == "zenith" => prefs::clear("zenith_skin"),
        "skin" => prefs::put("zenith_skin", value),
        "window-glass" => prefs::put("zenith_glass", value),
        "region" => zp::set_region(value),
        "equalizer:preset" => crate::eq::choose(value),
        _ if crate::scrobblers::choose(id, value) || crate::vocals::choose(id, value) => {
            return rerender()
        }
        "logs:level" => crate::logs::choose(value),
        "audio-output" if value.is_empty() => prefs::clear(crate::sound::OUTPUT),
        "audio-output" => prefs::put(crate::sound::OUTPUT, value),
        "start-page" if value == "auto" => prefs::clear("zenith_start_page"),
        "start-page" => prefs::put("zenith_start_page", value),
        "panel-gap" => {
            match value.parse::<u32>().ok().filter(|v| *v > 0) {
                Some(px) => prefs::put(PANEL_GAP, &px.to_string()),
                None => prefs::clear(PANEL_GAP),
            }
            with_window(apply_panel_gap);
        }
        "zoom" => {
            let z = value.parse::<f32>().unwrap_or(1.0);
            with_window(|w| set_zoom(w, z));
        }
        _ => {
            if let Some(entry) = crate::plugin_opts::choose(id, value) {
                applied(entry);
                return rerender();
            }
            let Some(key) = quality_key(id) else { return };
            if value == "auto" {
                prefs::clear(key);
            } else {
                prefs::put(key, value);
            }
            zp::quality_restore();
        }
    }
    applied(id);
    rerender();
}

fn select(w: &AppWindow, id: &str, anchor: [f32; 4]) {
    let Some((opts, cur)) = select_of(id) else {
        return;
    };
    w.global::<Settings>().set_menu_row(id.into());
    let id = id.to_string();
    let items: Vec<MenuItem> = opts
        .iter()
        .map(|(v, l)| MenuItem {
            key: v.as_str().into(),
            section: SharedString::new(),
            label: l.as_str().into(),
            hint: SharedString::new(),
            mark: *v == cur,
            danger: false,
        })
        .collect();
    crate::menu::open(w, "settings", anchor, items, move |_, key| choose(&id, key));
}

fn range(id: &str, i: i32) {
    match id {
        "balance" => prefs::put("zenith_balance", &(i * 5 - 100).to_string()),
        "equalizer:bass" => crate::eq::set_bass(i),
        "lyrics-offset" => prefs::put(
            "zenith_lyrics_sync_offset_ms",
            &(OFFSET_MIN + i * OFFSET_STEP).to_string(),
        ),
        _ => {
            if let Some(entry) = crate::plugin_opts::range(id, i) {
                applied(entry);
                rerender();
            }
            return;
        }
    }
    applied(id);
    rerender();
}

fn text(id: &str, value: &str) {
    // bez przerysowania: pole trzyma kursor; listę zmienia dopiero zapis
    match id {
        "local-files" => return MANUAL.with(|m| *m.borrow_mut() = Some(value.to_string())),
        "proxy" => return PROXY.with(|p| p.borrow_mut().draft = Some(value.to_string())),
        "handoff:join" => return JOIN_CODE.with(|c| *c.borrow_mut() = value.to_string()),
        "block-artists:add" => return crate::blocklist::text(value),
        _ if crate::eq::text(id, value)
            || crate::scrobblers::text(id, value)
            || crate::remote::text(id, value)
            || crate::room::text(id, value)
            || crate::colors::text(id, value) =>
        {
            return
        }
        "handoff:server" => {
            return RELAY_SERVER.with(|s| *s.borrow_mut() = Some(value.to_string()))
        }
        _ => {}
    }
    if id != "font" {
        if let Some(entry) = crate::plugin_opts::text(id, value) {
            applied(entry);
        }
        return;
    }
    let f = clean_font(value);
    if f.is_empty() {
        prefs::clear("zenith_font");
    } else {
        prefs::put("zenith_font", &f);
    }
    // bez przerysowania listy: pole trzyma kursor i zaznaczenie
    applied(id);
    patch(id, |r| r.note = font_note(&f));
}

pub fn open_url(url: &str) {
    if let Err(e) = open::that_detached(url) {
        zp::diag::warn(format!("[native] settings link: {e}"));
    }
}

fn press(id: &str, which: i32) {
    if let Some(view) = crate::plugin_opts::view(id) {
        return with_window(|w| w.global::<crate::ui::Nav>().invoke_go(view.into()));
    }
    let mut keys = false;
    with_window(|w| {
        keys = crate::keys::settings_press(w, id)
            || crate::hotkeys::settings_press(w, id, which)
            || crate::remote::press(w, id)
            || crate::room::press(id, which == 2)
            || crate::lyricsrc::press(id, which)
            || crate::vocals::press(id)
            || crate::colors::press(id, which)
            || crate::user_plugins::press(id)
            || crate::eq::press(id, which)
            || crate::plugin_opts::press(id, which)
            || crate::linux_notes::press(id)
    });
    if keys {
        return rerender();
    }
    let version = env!("CARGO_PKG_VERSION");
    match (id, which) {
        ("local-files", _) => match MANUAL.with(|m| m.borrow().clone()) {
            Some(p) => {
                add_folder(&p);
                MANUAL.with(|m| *m.borrow_mut() = Some(String::new()));
                rerender();
            }
            None => pick_folder(),
        },
        ("playlist-manager", _) => crate::playlists::open(),
        ("move-music", _) => crate::transfer::open_move(None),
        _ if crate::account::press(id, which)
            || crate::update::press(id, which)
            || crate::taste::press(id) =>
        {
            rerender()
        }
        _ if crate::scrobblers::press(id, rerender) => rerender(),
        _ if crate::history::press(id, rerender) => rerender(),
        ("block-artists:current" | "block-artists:add", _) => {
            if crate::blocklist::press(id) {
                rerender();
            }
        }
        ("app-icon", 2) => {
            prefs::clear("zenith_app_icon");
            with_window(crate::app_icon::apply);
            rerender();
        }
        ("app-icon", _) => pick_icon(),
        ("proxy", 2) if PROXY.with(|p| p.borrow().note == Some("proxyRestart")) => {
            crate::shell::restart()
        }
        ("proxy", _) => proxy_save(),
        ("backup", 2) => backup(false),
        ("backup", _) => backup(true),
        ("handoff", _) => copy_code(zp::relay::relay_code()),
        ("handoff:join", _) => handoff_join(),
        ("handoff:linked", 2) => {
            zp::relay::group_leave();
            rerender();
        }
        ("handoff:linked", _) => copy_code(zp::relay::group_reset()),
        ("handoff:server", _) => relay_server_save(),
        ("logs", 2) => expand("logs"),
        ("logs", _) => {
            copy(&zp::report_text(crate::logs::level()), "logsCopied");
        }
        ("report", _) => {
            if copy(&zp::report_text(zp::LogLevel::Debug), "reportCopied") {
                open_url(&zp::bug_url());
            }
        }
        ("replay-onboarding", _) => crate::onboarding::replay(),
        ("releases", _) => open_url(&crate::update::release_url()),
        ("community", _) => open_url(DISCORD_URL),
        ("support", _) => open_url(DONATE_URL),
        // AGPL: źródło tej wersji, która działa, a nie bieżące main
        ("license", 2) => open_url(&format!("https://github.com/{GITHUB_REPO}/tree/v{version}")),
        ("license", _) => with_window(crate::licenses::show),
        _ => {}
    }
}

fn expand(id: &str) {
    let Some(e) = entry(id) else { return };
    let open = ST.with(|st| {
        let mut st = st.borrow_mut();
        // wiersz, do którego prowadził link, jest rozwinięty także bez wpisu w `open`
        let linked = st.target == e.id;
        if linked {
            st.target.clear();
        }
        let open = !st.open.remove(e.id) && !linked;
        if open {
            st.open.insert(e.id);
        }
        open
    });
    if e.id == "logs" && !open {
        crate::logs::drop_lines();
    }
    rerender();
}

/// ArmedButton: pierwszy klik uzbraja na 3 s, drugi przywraca domyślne w dziale.
fn restore(w: &AppWindow) {
    let armed = ST.with(|st| st.borrow().armed);
    let s = w.global::<Settings>();
    if !armed {
        let t = slint::Timer::default();
        t.start(
            slint::TimerMode::SingleShot,
            std::time::Duration::from_secs(3),
            || {
                ST.with(|st| disarm(&mut st.borrow_mut()));
                with_window(|w| w.global::<Settings>().set_armed(false));
            },
        );
        ST.with(|st| {
            let mut st = st.borrow_mut();
            st.armed = true;
            st.armed_timer = Some(t);
        });
        s.set_armed(true);
        return;
    }
    let cat = ST.with(|st| {
        let mut st = st.borrow_mut();
        disarm(&mut st);
        CATS[st.cat]
    });
    s.set_armed(false);
    for e in SETTINGS.iter().filter(|e| e.cat == cat) {
        match e.kind {
            Kind::Flag(key, _) => prefs::clear(key),
            Kind::Plugin => {
                if let Some(p) = plugin(e.id).filter(|p| !p.always) {
                    set_plugin(p.id, p.default);
                }
            }
            Kind::Own => {}
        }
        crate::plugin_opts::keys(e.id).for_each(prefs::clear);
        for (_, keys) in RESET.iter().filter(|r| r.0 == e.id) {
            keys.iter().for_each(|k| prefs::clear(k));
        }
    }
    // ustawienia, które poza bazą żyją też w silniku albo systemie
    match cat {
        "sound" => crate::sound::output(),
        "playback" => zp::quality_restore(),
        "look" => {
            zp::set_region("");
            set_zoom(w, 1.0);
        }
        "system" => {
            autostart(false, false);
        }
        _ => {}
    }
    crate::appearance::repaint();
    crate::sound::apply();
    crate::toast::push(&tr("settingsRestored"), crate::toast::Tone::Success);
    render(w);
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
    let s = w.global::<Settings>();
    s.on_pick(|i| pick(i.max(0) as usize));
    s.on_search(|q| {
        ST.with(|st| {
            let mut st = st.borrow_mut();
            st.query = q.to_string();
            disarm(&mut st);
        });
        rerender();
    });
    s.on_toggle(|id| toggle(&id));
    let weak = w.as_weak();
    s.on_select(move |id, x, y, wd, h| {
        if let Some(w) = weak.upgrade() {
            select(&w, &id, [x, y, wd, h]);
        }
    });
    s.on_range(|id, i| range(&id, i));
    s.on_item(|id, i| item(&id, i.max(0) as usize));
    s.on_band(|i, step| {
        crate::eq::set_band(i.max(0) as usize, crate::eq::MIN_DB + step);
        rerender();
    });
    s.on_text(|id, v| text(&id, &v));
    s.on_press(|id, which| press(&id, which));
    s.on_expand(|id| expand(&id));
    s.on_revealed(|| ST.with(|st| st.borrow_mut().revealed = true));
    s.on_log_view(crate::logs::view);
    s.on_filter_picked(|i| {
        ST.with(|st| st.borrow_mut().filter = (i.max(0) as usize).min(4));
        rerender();
    });
    s.on_open_cat(|cat| {
        if let Some(i) = CATS.iter().position(|c| *c == cat.as_str()) {
            pick(i);
        }
    });
    let weak = w.as_weak();
    s.on_restore(move || {
        if let Some(w) = weak.upgrade() {
            restore(&w);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_ignores_accents_and_finds_words_inside() {
        let t = search_text(&["Wyłącznik czasowy".into(), "Crossfade".into()]);
        assert!(matches(&t, &words("wylacz")));
        assert!(matches(&t, &words("fade")));
        assert!(!matches(&t, &words("xyz")));
        let ab = search_text(&["A-B loop".into()]);
        assert!(matches(&ab, &words("ab loop")));
    }

    #[test]
    fn every_plugin_entry_has_metadata() {
        for e in SETTINGS.iter().filter(|e| matches!(e.kind, Kind::Plugin)) {
            assert!(plugin(e.id).is_some(), "{}", e.id);
        }
        assert!(plugin("loudness-normalization").is_some_and(|p| p.default));
    }
}

