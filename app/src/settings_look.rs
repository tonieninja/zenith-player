// Strona Ustawień: 7 działów z kartami na wierszach rejestru z settings.rs.
use super::*;

struct Section {
    id: &'static str,
    name: &'static str,
    cards: &'static [Card],
}

struct Card {
    id: &'static str,
    name: &'static str,
    /// Numer z Icons.all w settings_look.slint.
    icon: i32,
    daily: &'static [&'static str],
    more: &'static [&'static str],
    /// Dawne działy, których linki prowadzą do tej karty; tu trafia też wpis rejestru spoza list.
    was: &'static [&'static str],
}

#[rustfmt::skip]
const SECTIONS: [Section; 7] = [
    Section { id: "account", name: "settingsCat_account", cards: &[
        Card { id: "accounts", name: "accounts", icon: 0, was: &["account"],
            daily: &["google-account", "browser-session", "music-taste", "remember-login"], more: &[] },
        Card { id: "services", name: "pluginCat_integrations", icon: 1, was: &[],
            daily: &["lastfm-scrobbler", "listenbrainz-scrobbler", "discord-rpc", "ytm-history"], more: &["spotify-play", "webhook"] },
    ] },
    Section { id: "play", name: "settingsSec_play", cards: &[
        Card { id: "sound", name: "settingsCat_sound", icon: 2, was: &["sound"],
            daily: &["audio-quality", "audio-output", "loudness-normalization", "equalizer"],
            more: &["night-mode", "balance", "mono-audio", "duck-on-voice"] },
        Card { id: "between", name: "settingsCard_between", icon: 3, was: &[],
            daily: &["crossfade", "gapless", "autoplay"], more: &["skip-silence", "trim-tails", "preload-next"] },
        Card { id: "playback", name: "settingsCat_playback", icon: 4, was: &["playback"],
            daily: &["remember-session", "fade-on-pause", "smooth-volume", "volume-step"],
            more: &["auto-pause-blur", "double-click", "open-player", "keep-awake"] },
    ] },
    Section { id: "lyrics", name: "settingsCat_lyrics", cards: &[
        Card { id: "lyrics-look", name: "settingsCard_lyrics", icon: 5, was: &["lyrics"],
            daily: &["lyrics-words", "lyrics-translate", "lyrics-romanize", "light-lyrics"], more: &["lyrics-furigana"] },
        Card { id: "lyrics-from", name: "settingsCard_lyricsFrom", icon: 6, was: &[],
            daily: &["lyrics-sources", "lyrics-offset", "smart-lyrics"], more: &[] },
        Card { id: "screens", name: "settingsCard_screens", icon: 7, was: &[],
            daily: &["karaoke", "lyrics-overlay", "second-screen-lyrics"], more: &[] },
    ] },
    Section { id: "look", name: "settingsCat_look", cards: &[
        Card { id: "theme", name: "settingsCard_theme", icon: 8, was: &["look"],
            daily: &["theme", "skin", "colors", "starred", "font", "zoom"], more: &["window-glass", "app-icon"] },
        Card { id: "player", name: "settingsCard_player", icon: 9, was: &[],
            daily: &["player-layout", "ambient-glow", "animated-cover", "music-video", "visualizer"],
            more: &["wave-seek", "dislike-count"] },
        Card { id: "window", name: "settingsCard_window", icon: 10, was: &[],
            daily: &["language", "region", "start-page", "discover"], more: &["mini-player", "queue-pin", "on-top", "panel-gap", "reduce-motion"] },
    ] },
    Section { id: "library", name: "settingsSec_library", cards: &[
        Card { id: "music", name: "settingsCat_library", icon: 11, was: &["library"],
            daily: &["downloads", "local-files", "own-server", "playlist-manager"], more: &["move-music"] },
        Card { id: "filters", name: "settingsCat_filters", icon: 12, was: &["filters"],
            daily: &["skip-disliked", "hide-explicit", "restricted-mode", "block-artists", "sponsorblock"],
            more: &["skip-ai-music", "age-bypass", "hidden-tracks", "hidden-shelves"] },
        Card { id: "keep", name: "settingsCard_keep", icon: 13, was: &[],
            daily: &["play-history", "backup", "auto-backup"], more: &[] },
    ] },
    Section { id: "devices", name: "settingsSec_devices", cards: &[
        Card { id: "keys", name: "settingsCat_shortcuts", icon: 14, was: &["shortcuts"],
            daily: &["keyboard-shortcuts", "global-hotkeys", "media-session", "taskbar-buttons"], more: &["dualsense-pad"] },
        Card { id: "phone", name: "settingsCat_devices", icon: 15, was: &["devices"],
            daily: &["remote-control", "handoff", "listening-room"], more: &["cast", "openrgb", "local-api"] },
    ] },
    Section { id: "system", name: "settingsCat_system", cards: &[
        Card { id: "start", name: "settingsCard_start", icon: 16, was: &["system"],
            daily: &["autostart", "system-tray", "track-notify", "release-notify"], more: &["dock-icon", "window-title", "zenith-links"] },
        Card { id: "updates", name: "settingsCard_updates", icon: 17, was: &[],
            daily: &["updates", "auto-update", "beta-updates"], more: &[] },
        Card { id: "advanced", name: "settingsCat_advanced", icon: 18, was: &["advanced"],
            daily: &["proxy", "yt-dlp", "youtube-rules", "logs"], more: &[] },
        Card { id: "own-plugins", name: "plugins", icon: 19, was: &["plugins"], daily: &["user-plugins"], more: &[] },
        Card { id: "about", name: "settingsCat_about", icon: 20, was: &["about"],
            daily: &["report", "crash-reports", "community", "support", "reset-all"], more: &["releases", "replay-onboarding", "license"] },
    ] },
];

/// Najczęściej zmieniane, w kolejności ikon z Icons.start.
const START: [&str; 6] = ["audio-quality", "equalizer", "crossfade", "player-layout", "language", "autostart"];
/// Wygląd na miniaturach pod kafelkami.
const SHOWN: [&str; 2] = ["theme", "skin"];
/// Tyle opcji włączonej wtyczki widać bez strzałki, reszta czeka pod nią.
const SHORT: usize = 3;

#[derive(Default)]
struct Look {
    /// 0 to początek, dalej SECTIONS.
    at: usize,
    more: HashSet<&'static str>,
    /// Karta, do której prowadził link.
    goal: &'static str,
}

thread_local! {
    static LOOK: RefCell<Look> = RefCell::default();
}

/// Miejsce wpisu: numer działu, karta i czy widać go bez „Więcej”.
fn place(id: &str, cat: &str) -> (usize, &'static Card, bool) {
    let cards = || SECTIONS.iter().enumerate().flat_map(|(i, s)| s.cards.iter().map(move |c| (i, c)));
    cards()
        .find(|(_, c)| c.daily.contains(&id) || c.more.contains(&id))
        .map(|(i, c)| (i, c, c.daily.contains(&id)))
        .or_else(|| cards().find(|(_, c)| c.was.contains(&cat)).map(|(i, c)| (i, c, false)))
        .unwrap_or((SECTIONS.len() - 1, &SECTIONS[SECTIONS.len() - 1].cards[0], false))
}

/// Działy do palety: id z linku „settings:…” i nazwa.
pub(crate) fn sections() -> Vec<(&'static str, String)> {
    SECTIONS.iter().map(|s| (s.id, tr(s.name))).collect()
}

pub(super) fn section_of(id: &str, cat: &str) -> (&'static str, String) {
    let s = &SECTIONS[place(id, cat).0];
    (s.id, tr(s.name))
}

/// Wpisy karty w kolejności z list; `more`: te pod „Więcej”, razem z wpisami rejestru, których listy nie znają.
fn entries_of(card: &Card, more: bool, signed_in: bool) -> Vec<&'static Entry> {
    let mut got: Vec<(usize, &Entry)> = SETTINGS
        .iter()
        .filter(|e| !hidden(e, signed_in))
        .filter_map(|e| {
            let (_, c, daily) = place(e.id, e.cat);
            let list = if more { c.more } else { c.daily };
            let at = list.iter().position(|id| *id == e.id).unwrap_or(usize::MAX);
            (c.id == card.id && daily != more).then_some((at, e))
        })
        .collect();
    got.sort_by_key(|g| g.0);
    got.into_iter().map(|g| g.1).collect()
}

/// Wpisy bieżącego działu dla „Przywróć domyślne”.
pub(super) fn entries() -> Vec<&'static Entry> {
    let at = LOOK.with(|l| l.borrow().at);
    SETTINGS.iter().filter(|e| at > 0 && place(e.id, e.cat).0 == at - 1).collect()
}

/// Wiersz z opcjami: przy wyłączonej nadrzędnej nie widać ich wcale, a krótkie stoją od razu bez strzałki.
fn lines(e: &'static Entry, open: bool, target: &str) -> Vec<SetRow> {
    if e.id == "user-plugins" {
        return crate::user_plugins::rows(Some(row(e, false, target)), false);
    }
    let mut first = row(e, false, target);
    if first.kind == 1 && !first.on {
        first.options = false;
        return vec![first];
    }
    // „downloads” czyta pliki z dysku, więc dopiero po rozwinięciu
    if first.kind == 1 && crate::plugin_opts::has(e.id) {
        let mut all = rows(e, true, target);
        if all.len() <= SHORT + 1 {
            all[0].options = false;
            return all;
        }
    }
    rows(e, open, target)
}

fn names(list: impl IntoIterator<Item = String>) -> String {
    let comma = match zp::i18n::chosen().as_str() {
        "ar" => "، ",
        "ja" | "zh-CN" | "zh-TW" => "、",
        _ => ", ",
    };
    list.into_iter().collect::<Vec<_>>().join(comma)
}

fn title(e: &Entry) -> String {
    text_in(e, &zp::i18n::current()).0
}

fn goto(w: &AppWindow, at: usize) {
    LOOK.with(|l| {
        let mut l = l.borrow_mut();
        l.at = at;
        l.goal = "";
    });
    let id = at.checked_sub(1).map_or("start", |i| SECTIONS[i].id);
    w.global::<crate::ui::Nav>().set_settings_cat(id.into());
}

/// „settings:about”, „settings:play” i „settings:sound:equalizer” trafiają do działu, karty albo wiersza.
pub(super) fn open(w: &AppWindow, tab: &str, cat: &str, id: &str) {
    let cat = if tab == "plugins" { "plugins" } else { cat };
    if let Some(i) = SECTIONS.iter().position(|s| s.id == cat && id.is_empty()) {
        return goto(w, i + 1);
    }
    let known = |c: &&str| SECTIONS.iter().any(|s| s.id == *c || s.cards.iter().any(|k| k.was.contains(c)));
    if !known(&cat) {
        return goto(w, 0);
    }
    let (at, card, daily) = place(id, cat);
    goto(w, at + 1);
    LOOK.with(|l| {
        let mut l = l.borrow_mut();
        if id.is_empty() {
            l.goal = card.id;
        } else if !daily {
            l.more.insert(card.id);
        }
    });
}

pub(super) fn pick(w: &AppWindow, i: usize) {
    goto(w, i.min(SECTIONS.len()));
    render(w);
}

/// Klik w tytuł nad wynikami szukania: dział z kartą.
pub(super) fn open_card(w: &AppWindow, id: &str) {
    let found = SECTIONS.iter().enumerate().find_map(|(i, s)| Some((i, s.cards.iter().find(|c| c.id == id)?)));
    if let Some((i, card)) = found {
        goto(w, i + 1);
        LOOK.with(|l| l.borrow_mut().goal = card.id);
        ST.with(|st| st.borrow_mut().revealed = false);
        render(w);
    }
}

pub(super) fn install(w: &AppWindow) {
    let s = w.global::<Settings>();
    let by_id = |id: &str| SECTIONS.iter().flat_map(|s| s.cards).find(|c| c.id == id).map(|c| c.id);
    s.on_more(move |id| {
        let Some(id) = by_id(&id) else { return };
        LOOK.with(|l| {
            let more = &mut l.borrow_mut().more;
            if !more.remove(id) {
                more.insert(id);
            }
        });
        rerender();
        with_window(lay_out);
    });
    s.on_picked(|id, v| crate::picks::pick(&id, &v));
    let weak = w.as_weak();
    // spis działów stoi jeden pod drugim, więc treść dojeżdża z tej samej strony
    s.on_turned(move |x, y, wd, way| {
        if let Some(w) = weak.upgrade() {
            crate::veil::swap(&w, [x, y, wd], way as f32 * 16.0);
        }
    });
    let weak = w.as_weak();
    s.on_grown(move |x, y, wd, by| {
        if let Some(w) = weak.upgrade() {
            crate::veil::below(&w, [x, y, wd], -by);
        }
    });
}

pub(super) fn render(w: &AppWindow) {
    let s = w.global::<Settings>();
    let signed_in = zp::innertube::signed_in_native();
    let (at, goal) = LOOK.with(|l| (l.borrow().at, l.borrow().goal));
    let (query, target, revealed) = ST.with(|st| {
        let st = st.borrow();
        (st.query.trim().to_string(), st.target.clone(), st.revealed)
    });
    let found = if revealed { "" } else { &target };
    let opened = |e: &Entry| e.id == target || ST.with(|st| st.borrow().open.contains(e.id));
    let more_open = |c: &Card| LOOK.with(|l| l.borrow().more.contains(c.id));
    let model = |v: Vec<String>| ModelRc::new(VecModel::from(v.into_iter().map(SharedString::from).collect::<Vec<_>>()));
    let start = tr("settingsStart");
    // spis działów zmienia się tylko z językiem, a nowy model odbiera fokus zakładce
    let cats: Vec<String> = std::iter::once(start.clone()).chain(SECTIONS.iter().map(|s| tr(s.name))).collect();
    if s.get_cats().iter().ne(cats.iter().map(SharedString::from)) {
        s.set_cats(model(cats));
    }
    s.set_placeholder(tr("settingsSearch").into());
    s.set_empty("".into());
    let groups: Vec<SetGroup> = if !query.is_empty() {
        s.set_cat(-1);
        let hits = find(&query);
        let mut words = query.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>();
        let mut groups = Vec::new();
        for sec in &SECTIONS {
            for card in sec.cards {
                let list = [false, true].into_iter().flat_map(|more| entries_of(card, more, signed_in));
                let mut rows: Vec<SetRow> = list
                    .filter(|e| e.id != "user-plugins")
                    .filter_map(|e| hits.get(e.id).map(|inner| lines(e, *inner || opened(e), "")))
                    .flatten()
                    .collect();
                if card.id == "own-plugins" {
                    rows.extend(crate::user_plugins::find(&std::mem::take(&mut words)));
                }
                if !rows.is_empty() {
                    groups.push(SetGroup {
                        cat: card.id.into(),
                        title: format!("{} › {}", tr(sec.name), tr(card.name)).into(),
                        rows: rows_model(rows),
                        ..Default::default()
                    });
                }
            }
        }
        if groups.is_empty() {
            s.set_empty(tr("settingsNoMatch").replace("{q}", &query).into());
        }
        groups
    } else if at == 0 {
        s.set_cat(0);
        s.set_title(start.clone().into());
        s.set_can_restore(false);
        crate::picks::show(&s.get_picks(), &SHOWN, |m| s.set_picks(m));
        vec![SetGroup {
            cat: "start".into(),
            title: start.into(),
            rows: rows_model(START.iter().filter_map(|id| Some(row(entry(id)?, false, ""))).map(plain).collect()),
            ..Default::default()
        }]
    } else {
        let sec = &SECTIONS[at - 1];
        s.set_cat(at as i32);
        s.set_title(tr(sec.name).into());
        s.set_can_restore(true);
        // wyższa karta idzie do krótszej kolumny
        let mut tall = [0usize; 2];
        let cards = sec.cards.iter().filter_map(|c| {
            let (daily, extra) = (entries_of(c, false, signed_in), entries_of(c, true, signed_in));
            if daily.is_empty() && extra.is_empty() {
                return None;
            }
            let open = more_open(c);
            let list = daily.iter().chain(extra.iter().filter(|_| open));
            let rows: Vec<SetRow> = list.flat_map(|e| lines(e, opened(e), found)).collect();
            let col = usize::from(tall[0] > 0 && tall[1] <= tall[0]);
            tall[col] += 2 + daily.len();
            Some(SetGroup {
                cat: c.id.into(),
                title: tr(c.name).into(),
                icon: c.icon,
                col: col as i32,
                more: if extra.is_empty() {
                    SharedString::new()
                } else if open {
                    tr("less").into()
                } else {
                    format!("{}: {}", tr("more"), names(extra.iter().map(|e| title(e)))).into()
                },
                open,
                target: !revealed && goal == c.id,
                rows: rows_model(rows),
            })
        });
        cards.collect()
    };
    if !refill(&s.get_groups(), &groups) {
        s.set_groups(ModelRc::new(VecModel::from(groups)));
    }
}

/// Początek pokazuje sam wybór: opcje są w dziale.
fn plain(mut r: SetRow) -> SetRow {
    r.options = false;
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_has_exactly_one_card() {
        let listed: Vec<&str> =
            SECTIONS.iter().flat_map(|s| s.cards).flat_map(|c| c.daily.iter().chain(c.more)).copied().collect();
        for id in &listed {
            assert!(entry(id).is_some(), "{id} zniknęło z rejestru");
            assert_eq!(listed.iter().filter(|x| *x == id).count(), 1, "{id}");
        }
        let shown: usize = SECTIONS
            .iter()
            .flat_map(|s| s.cards)
            .map(|c| entries_of(c, false, true).len() + entries_of(c, true, true).len())
            .sum();
        assert_eq!(shown, SETTINGS.iter().filter(|e| !hidden(e, true)).count());
    }

    #[test]
    fn old_links_still_find_their_place() {
        let old = [
            "account", "playback", "sound", "filters", "lyrics", "look", "library", "shortcuts", "devices", "system",
            "advanced", "about", "plugins",
        ];
        for cat in old {
            let (_, card, _) = place("", cat);
            assert!(card.was.contains(&cat), "{cat}");
        }
        assert_eq!(place("equalizer", "sound").1.id, "sound");
        // wpis, którego listy jeszcze nie znają, zostaje przy swoim dawnym dziale
        let (at, card, daily) = place("nowy", "lyrics");
        assert_eq!((SECTIONS[at].id, card.id, daily), ("lyrics", "lyrics-look", false));
    }

    // nic, co otwiera port, czyta pada albo wysyła dane, nie rusza bez zgody
    #[test]
    fn rare_and_outgoing_features_start_switched_off() {
        for id in [
            "dualsense-pad", "listening-room", "remote-control", "webhook", "zenith-links", "discord-rpc",
            "lastfm-scrobbler", "listenbrainz-scrobbler", "ytm-history", "sponsorblock", "dislike-count",
            "duck-on-voice", "discover",
        ] {
            assert!(!plugin(id).expect(id).default, "{id}");
        }
    }
}
