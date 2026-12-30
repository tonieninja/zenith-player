use crate::notifications::toast;
use crate::ui::{AppWindow, Lyrics, Nav, PlainLine, Theme};
use serde_json::{json, Value};
use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};
use std::cell::{Cell, RefCell};
use std::time::Duration;
use zenith_player_lib as zp;
use zenith_player_lib::native_audio::{self as na, headless};
use zenith_player_lib::lyrics::studio;
use zenith_player_lib::prefs;

const LEAD_S: f64 = 0.12;
const STEP_MS: i64 = 500;
const LIMIT_MS: i64 = 30_000;
const SCALE_MIN: i32 = 80;
const SCALE_MAX: i32 = 180;
const SCALE_KEY: &str = "zenith_lyrics_scale";
const FIXES_KEY: &str = "zenith_lyrics_fixes";
const OFFSET_KEY: &str = "zenith_lyrics_sync_offset_ms";
const RETRY_EVERY: std::time::Duration = std::time::Duration::from_secs(15);
const RETRY_TRIES: u32 = 40;
const EXTRA_RETRY: Duration = Duration::from_secs(5);
const EXTRA_TRIES: u32 = 3;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Verse {
    pub text: String,
    pub roman: Option<String>,
    pub trans: Option<String>,
    pub bg: Option<String>,
    pub bg_words: Vec<(f64, usize)>,
    pub right: bool,
    pub ruby: Option<Ruby>,
}

pub type Ruby = Vec<(String, Option<String>)>;

fn wants_furigana(lines: &[String]) -> bool {
    let has = |f: fn(char) -> bool| lines.iter().any(|l| l.chars().any(f));
    let kana = |c| matches!(c, '\u{3040}'..='\u{30ff}' | '\u{31f0}'..='\u{31ff}' | '\u{ff66}'..='\u{ff9f}');
    let han = |c| matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}');
    has(kana) && has(han)
}

pub const ROMAN_ONLY: &str = "zenith_lyrics_roman_only";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Extra {
    Roman,
    Trans,
    Ruby,
}

enum Got {
    Lines(Vec<Option<String>>),
    Ruby(Vec<Option<Ruby>>),
}

impl Extra {
    fn key(self) -> &'static str {
        match self {
            Extra::Roman => "zenith_lyrics_romanize",
            Extra::Trans => "zenith_lyrics_translate",
            Extra::Ruby => "zenith_lyrics_furigana",
        }
    }

    fn on(self) -> bool {
        prefs::value(self.key()).as_deref() == Some("1")
    }
}

pub fn active_index(times: &[f64], t: f64) -> Option<usize> {
    let t = t + LEAD_S;
    let mut idx = times.iter().rposition(|&x| t >= x)?;
    while idx > 0 && times[idx - 1] == times[idx] {
        idx -= 1;
    }
    Some(idx)
}

pub fn until_change(times: &[f64], t: f64, idx: Option<usize>) -> Option<f64> {
    let t = t + LEAD_S;
    let mut j = idx.map_or(0, |i| i + 1);
    while j < times.len() && times[j] <= t {
        j += 1;
    }
    times.get(j).map(|x| (x - t).max(0.0))
}

pub fn offset_text(ms: i64, lang: &str) -> String {
    let v = format!("{:.1}", ms.abs() as f64 / 1000.0);
    let v = if ["en", "ja", "ko", "zh", "th", "he", "hi"]
        .iter()
        .any(|l| lang.starts_with(l))
    {
        v
    } else {
        v.replace('.', ",")
    };
    let sign = match ms.signum() {
        1 => "+",
        -1 => "-",
        _ => "",
    };
    format!("{sign}{v} s")
}

#[derive(Default)]
struct St {
    id: String,
    gen: u64,
    state: i32,
    times: Vec<f64>,
    lines: Vec<Verse>,
    plain: Vec<String>,
    roman: Option<Vec<Option<String>>>,
    trans: Option<(String, Vec<Option<String>>)>,
    ruby: Option<Vec<Option<Ruby>>>,
    timing: Vec<crate::lyrics::karaoke::Timing>,
    idx: Option<usize>,
    track: Value,
    provider: String,
    last: Option<zenith_player_lib::lyrics::LyricsResult>,
    asking: bool,
    area: [f32; 4],
    offset_ms: i64,
    hover_y: Option<f32>,
    rail: Option<crate::lyrics::scroller_windows::Rail>,
}

thread_local! {
    static ST: Box<RefCell<St>> = Box::default();
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::new(slint::Weak::default());
    static NEXT: Timer = Timer::default();
    static ASKED: Cell<Option<Extra>> = const { Cell::new(None) };
    static BUSY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static AGAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static SHOWN: Cell<u32> = const { Cell::new(0) };
    static HOLD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl St {
    fn texts(&self) -> Vec<String> {
        match self.state {
            1 => self.lines.iter().map(|v| v.text.clone()).collect(),
            2 => self.plain.clone(),
            _ => Vec::new(),
        }
    }

    fn latin(&self, i: usize) -> Option<String> {
        if !crate::settings::plugin_options::flag(ROMAN_ONLY, false) {
            return None;
        }
        self.extra(Extra::Roman, i)
    }

    fn timing_of(&self, i: usize) -> crate::lyrics::karaoke::Timing {
        let mut t = self.timing.get(i).cloned().unwrap_or_default();
        if !t.words.is_empty() && self.latin(i).is_some() {
            t.words.clear();
        }
        t
    }

    fn extra(&self, kind: Extra, i: usize) -> Option<String> {
        let lines = match kind {
            Extra::Roman => self.roman.as_ref(),
            Extra::Trans => self.trans.as_ref().map(|t| &t.1),
            Extra::Ruby => None,
        };
        lines.filter(|_| kind.on())?.get(i)?.clone()
    }

    fn ruby(&self, i: usize) -> Option<Ruby> {
        let all = self.ruby.as_ref().filter(|_| Extra::Ruby.on())?;
        all.get(i)?.clone()
    }

    fn verses(&self) -> Vec<Verse> {
        let mut out = self.lines.clone();
        for (i, v) in out.iter_mut().enumerate() {
            v.trans = self.extra(Extra::Trans, i);
            if let Some(latin) = self.latin(i) {
                v.text = latin;
                continue;
            }
            v.roman = self.extra(Extra::Roman, i);
            if let Some(r) = self.ruby(i) {
                v.text = r.iter().map(|p| p.0.as_str()).collect();
                v.ruby = Some(r);
            }
        }
        out
    }
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

fn size(w: &AppWindow) -> [f32; 2] {
    let s = w.window().size().to_logical(w.window().scale_factor());
    [s.width, s.height]
}

fn font([vw, vh]: [f32; 2], k: f32, min: f32, max: f32, page: Option<[f32; 2]>) -> f32 {
    let base = match page {
        Some([w, h]) => (w * 0.037).min(h * 0.09).clamp(18.0, 44.0) * k / 0.02,
        None if crate::player::cinema_mode::stage() => (vw * 0.029).min(vh * 0.052).clamp(24.0, 88.0),
        None => (vw * k).clamp(min, max),
    };
    base * scale_pct() as f32 / 100.0
}

fn page(w: &AppWindow, area: [f32; 4]) -> Option<[f32; 2]> {
    w.global::<Lyrics>().get_page().then_some([area[2], area[3]])
}

fn scale_pct() -> i32 {
    prefs::value(SCALE_KEY)
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| *v != 0.0)
        .map_or(100, |v| (v as i32).clamp(SCALE_MIN, SCALE_MAX))
}

fn fixes() -> Vec<Value> {
    prefs::value(FIXES_KEY)
        .and_then(|s| serde_json::from_str::<Vec<Value>>(&s).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.is_array() && !e[1].is_null())
        .collect()
}

fn song_offset(id: &str) -> i64 {
    fixes()
        .iter()
        .find(|e| e[0].as_str() == Some(id))
        .and_then(|e| e[1]["offsetMs"].as_f64())
        .map_or(0, |v| v as i64)
}

fn song_source(id: &str) -> String {
    let all = fixes();
    let fix = all.iter().find(|e| e[0].as_str() == Some(id));
    fix.and_then(|e| e[1]["source"].as_str()).unwrap_or("Auto").to_string()
}

fn save_song_offset(id: &str, ms: i64) {
    save_fix(id, "offsetMs", (ms != 0).then(|| json!(ms)));
}

fn save_fix(id: &str, key: &str, value: Option<Value>) {
    let mut all = fixes();
    let mut fix = all
        .iter()
        .find(|e| e[0].as_str() == Some(id))
        .map(|e| e[1].clone())
        .unwrap_or_else(|| json!({}));
    all.retain(|e| e[0].as_str() != Some(id));
    match value {
        Some(v) => fix[key] = v,
        None => {
            fix.as_object_mut().map(|o| o.remove(key));
        }
    }
    let keep = fix
        .as_object()
        .is_some_and(|o| o.values().any(|v| !v.is_null() && v != "" && v != 0));
    if keep {
        all.insert(0, json!([id, fix]));
    }
    all.truncate(300);
    prefs::put(FIXES_KEY, &Value::from(all).to_string());
}

fn global_offset() -> i64 {
    prefs::value(OFFSET_KEY)
        .and_then(|v| v.parse::<f64>().ok())
        .map_or(0, |v| (v as i64).clamp(-3000, 3000))
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|x| *x.borrow_mut() = w.as_weak());
    let l = w.global::<Lyrics>();
    show_scale(&l);
    show_extras(&l);
    l.on_area(|x, y, width, height| {
        let (plain, opening) = ST.with(|s| {
            let mut s = s.borrow_mut();
            let wider = s.area[2] != width;
            let opening = s.area[2] <= 0.0 && s.rail.is_none();
            s.area = [x, y, width, height];
            (wider && s.state == 2 && s.ruby.is_some(), opening)
        });
        let whole: fn(&AppWindow) = match (plain, opening) {
            (true, _) => show_lines,
            (_, true) => rebuild_after_frame,
            _ => rebuild,
        };
        if width <= 0.0 || height <= 0.0 || !crate::window::resize::going() {
            return with_window(whole);
        }
        with_window(|w| {
            let rect = rail_rect(w, [x, y, width, height]);
            with_rail(w, |r, _| r.shift(rect));
        });
        crate::window::resize::settle(("lyrics", 0), move || with_window(whole));
    });
    l.on_tool(|name| with_window(|w| tool(w, &name)));
    l.on_sources(|x, y, width, height| with_window(|w| sources(w, [x, y, width, height])));
    l.on_search(|title, artist| with_window(|w| search(w, &title, &artist)));
    l.on_blank(|s| s.trim().is_empty());
    l.on_cancel_search(|| {
        ST.with(|s| s.borrow_mut().asking = false);
        with_window(|w| {
            w.global::<Lyrics>().set_asking(false);
            rebuild(w);
        });
    });
    l.on_pick(|y| with_window(|w| pick(w, y)));
    l.on_menu(|at, x, y| {
        with_window(|w| {
            let at = at * w.window().scale_factor();
            let row = ST.with(|s| s.borrow().rail.as_ref().and_then(|r| r.row_at(at)));
            copy_menu(w, row, [x, y, 0.0, 0.0]);
        });
    });
    l.on_menu_row(|row, x, y| with_window(|w| copy_menu(w, usize::try_from(row).ok(), [x, y, 0.0, 0.0])));
    {
        l.on_hover(|y| {
            ST.with(|s| s.borrow_mut().hover_y = (y >= 0.0).then_some(y));
            with_window(|w| with_rail(w, |_, _| Ok(())));
        });
        l.on_wheel(|dy| with_window(|w| with_rail(w, |r, k| r.scroll_by(-dy * k))));
    }
}

fn show_scale(l: &Lyrics) {
    let pct = scale_pct();
    l.set_scale(pct);
    l.set_scale_min(pct <= SCALE_MIN);
    l.set_scale_max(pct >= SCALE_MAX);
}

fn show_extras(l: &Lyrics) {
    l.set_romanize_on(Extra::Roman.on());
    l.set_translate_on(Extra::Trans.on());
    l.set_furigana_on(Extra::Ruby.on());
    l.set_overlay_on(crate::settings::plugin_on("lyrics-overlay"));
    l.set_second_on(crate::settings::plugin_on("second-screen-lyrics"));
}

pub fn tools_changed() {
    with_window(|w| show_extras(&w.global::<Lyrics>()));
}

pub fn extras_changed() {
    tools_changed();
    for kind in [Extra::Roman, Extra::Trans, Extra::Ruby] {
        want(kind, 0);
    }
    with_window(show_lines);
}

pub fn known_changed() {
    ST.with(|s| s.borrow_mut().trans = None);
    want(Extra::Trans, 0);
    with_window(show_lines);
}

fn want(kind: Extra, tries: u32) {
    let lang = zenith_player_lib::innertube::native_lang();
    let (gen, lines) = ST.with(|s| {
        let s = s.borrow();
        let have = match kind {
            Extra::Roman => s.roman.is_some(),
            Extra::Trans => s.trans.as_ref().is_some_and(|t| t.0 == lang),
            Extra::Ruby => s.ruby.is_some(),
        };
        (s.gen, (!have && kind.on()).then(|| s.texts()))
    });
    let Some(lines) = lines.filter(|l| match kind {
        Extra::Ruby => wants_furigana(l),
        _ => l.iter().any(|t| !t.trim().is_empty()),
    }) else {
        return explain(kind);
    };
    let asked = lines.clone();
    zp::rt::spawn(async move {
        let res = match kind {
            Extra::Roman => zp::romanize_lyrics(lines).await.map(Got::Lines),
            Extra::Trans => zp::translate_lyrics(lines, lang.clone())
                .await
                .map(Got::Lines),
            Extra::Ruby => zp::furigana_lyrics(lines).await.map(Got::Ruby),
        };
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|s| s.borrow().gen != gen || s.borrow().texts() != asked) {
                return;
            }
            match res {
                Ok(got) => {
                    ST.with(|s| match (kind, got) {
                        (Extra::Ruby, Got::Ruby(v)) => s.borrow_mut().ruby = Some(v),
                        (Extra::Trans, Got::Lines(v)) => s.borrow_mut().trans = Some((lang, v)),
                        (_, Got::Lines(v)) => s.borrow_mut().roman = Some(v),
                        (_, Got::Ruby(_)) => {}
                    });
                    explain(kind);
                    with_window(show_lines);
                }
                Err(e) => {
                    zp::diag::warn(format!("[app] lyrics {kind:?}: {e}"));
                    if tries < EXTRA_TRIES {
                        Timer::single_shot(EXTRA_RETRY, move || {
                            if ST.with(|s| s.borrow().gen) == gen {
                                want(kind, tries + 1);
                            }
                        });
                    } else if ASKED.take() == Some(kind) {
                        toast::push(&tr("studioFailed"), toast::Tone::Error);
                    }
                }
            }
        });
    });
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn explain(kind: Extra) {
    let key = match kind {
        Extra::Trans => "lyricsNoTrans",
        Extra::Roman => "lyricsNoRoman",
        Extra::Ruby => return,
    };
    let empty = ST.with(|s| {
        let s = s.borrow();
        let ready = if kind == Extra::Roman { s.roman.is_some() } else { s.trans.is_some() };
        ready && (0..s.texts().len()).all(|i| s.extra(kind, i).is_none())
    });
    if ASKED.get() == Some(kind) && kind.on() {
        ASKED.set(None);
        if empty {
            toast::push(&tr(key), toast::Tone::Info);
        }
    }
}

pub fn back(w: &AppWindow) {
    let gone = ST.with(|s| {
        let s = s.borrow();
        s.rail.is_none() && s.state == 1 && s.area[2] > 0.0
    });
    if gone && crate::engine::visible() {
        rebuild_after_frame(w);
    }
}

pub fn rested(w: &AppWindow) {
    with_rail(w, |_, _| Ok(()));
}

#[cfg(windows)]
pub fn hold(w: &AppWindow, on: bool) {
    if HOLD.replace(on) != on {
        rebuild(w);
    }
}

pub fn restyle(w: &AppWindow) {
    show_lines(w);
}

fn show_lines(w: &AppWindow) {
    let turn = SHOWN.get().wrapping_add(1);
    SHOWN.set(turn);
    let (area, kana) = ST.with(|s| {
        let s = s.borrow();
        let n = if s.state == 2 { s.plain.len() } else { 0 };
        (s.area, (0..n).map(|i| s.ruby(i)).collect::<Vec<_>>())
    });
    let ruby = plain_ruby(w, area, &kana);
    if SHOWN.get() != turn {
        return;
    }
    let (lines, subs) = ST.with(|s| {
        let s = s.borrow();
        let mut ruby = ruby.into_iter();
        let lines: Vec<PlainLine> = s
            .plain
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let latin = s.latin(i);
                let (ruby, pad) = ruby.next().flatten().filter(|_| latin.is_none()).unzip();
                let roman = s.extra(Extra::Roman, i).filter(|_| latin.is_none());
                PlainLine {
                    text: latin.as_deref().unwrap_or(t).into(),
                    roman: roman.unwrap_or_default().into(),
                    trans: s.extra(Extra::Trans, i).unwrap_or_default().into(),
                    ruby: ruby.unwrap_or_default(),
                    ruby_pad: pad.unwrap_or_default(),
                }
            })
            .collect();
        let subs = lines
            .iter()
            .any(|l| !l.roman.is_empty() || !l.trans.is_empty() || l.ruby.size().width > 0);
        (lines, subs)
    });
    let l = w.global::<Lyrics>();
    l.set_kanji(ST.with(|s| wants_furigana(&s.borrow().texts())));
    l.set_plain_subs(subs);
    l.set_plain(ModelRc::new(VecModel::from(lines)));
    rebuild(w);
}

fn plain_ruby(w: &AppWindow, area: [f32; 4], kana: &[Option<Ruby>]) -> Vec<Option<(slint::Image, f32)>> {
    let width = area[2];
    if width <= 0.0 || kana.iter().all(Option::is_none) {
        return Vec::new();
    }
    let k = w.window().scale_factor();
    let p = match crate::graphics::text_painter::Painter::new(k) {
        Ok(p) => p,
        Err(e) => {
            zp::diag::warn(format!("[app] kana: {e}"));
            return Vec::new();
        }
    };
    let theme = w.global::<Theme>();
    let fs = font(size(w), 0.02, 17.0, 24.0, page(w, area));
    let ink = if w.global::<Lyrics>().get_lit() { theme.get_lamp_soft() } else { theme.get_text_primary() };
    let t = &p.tile;
    t.set_family(theme.get_lyrics_font());
    kana.iter()
        .enumerate()
        .map(|(i, ruby)| {
            let ruby = ruby.as_ref()?;
            let text: String = ruby.iter().map(|p| p.0.as_str()).collect();
            let (tile, _, pad) = p.ruby(ruby, Vec::new(), fs, ink, 1.45, || {
                t.set_text(text.into());
                t.set_font_size(fs);
                t.set_weight(560);
                t.set_tracking(-0.016);
                t.set_italic(false);
                t.set_right(false);
                t.set_lhf(1.45 / crate::graphics::text_painter::OUTFIT_LH);
                t.set_ink(ink);
                t.set_wrap_width(width);
                p.snapshot(width, t.get_text_height())
            });
            let pad = if i == 0 { 0.0 } else { pad as f32 / k };
            Some((crate::graphics::text_painter::image(&tile), pad))
        })
        .collect()
}

fn show_offset(w: &AppWindow, ms: i64) {
    let l = w.global::<Lyrics>();
    l.set_offset_text(offset_text(ms, &zenith_player_lib::innertube::native_lang()).into());
    l.set_offset_zero(ms == 0);
    l.set_offset_min(ms <= -LIMIT_MS);
    l.set_offset_max(ms >= LIMIT_MS);
}

fn tool(w: &AppWindow, name: &str) {
    match name {
        "later" | "earlier" | "offset-reset" => {
            let (id, cur) = ST.with(|s| (s.borrow().id.clone(), s.borrow().offset_ms));
            let next = match name {
                "later" => cur - STEP_MS,
                "earlier" => cur + STEP_MS,
                _ => 0,
            }
            .clamp(-LIMIT_MS, LIMIT_MS);
            ST.with(|s| s.borrow_mut().offset_ms = next);
            save_song_offset(&id, next);
            show_offset(w, next);
            sync(w);
        }
        "smaller" | "larger" => {
            let step = if name == "smaller" { -10 } else { 10 };
            let pct = (scale_pct() + step).clamp(SCALE_MIN, SCALE_MAX);
            prefs::put(SCALE_KEY, &pct.to_string());
            show_scale(&w.global::<Lyrics>());
            show_lines(w);
        }
        "romanize" | "translate" | "furigana" => {
            let kind = match name {
                "romanize" => Extra::Roman,
                "furigana" => Extra::Ruby,
                _ => Extra::Trans,
            };
            prefs::put(kind.key(), if kind.on() { "0" } else { "1" });
            show_extras(&w.global::<Lyrics>());
            ASKED.set(kind.on().then_some(kind));
            want(kind, 0);
            show_lines(w);
        }
        "karaoke" => crate::audio::vocal_separation::toggle_vocals(),
        "overlay" => crate::settings::toggle_entry("lyrics-overlay"),
        "second-screen" => crate::settings::toggle_entry("second-screen-lyrics"),
        "manage" => w.global::<Nav>().invoke_go("settings:lyrics:lyrics-sources".into()),
        _ => {}
    }
}

fn pick(w: &AppWindow, y: f32) {
    let k = w.window().scale_factor();
    let hit = ST.with(|s| {
        let mut s = s.borrow_mut();
        let i = s.rail.as_ref()?.row_at(y * k)?;
        s.rail.as_mut()?.follow();
        Some(s.times[i] - (s.offset_ms + global_offset()) as f64 / 1000.0)
    });
    if let Some(t) = hit {
        headless::api_command(&json!({ "cmd": "seek", "value": t.max(0.0) }));
        crate::player::player_bar::poke();
    }
}

fn copy_menu(w: &AppWindow, row: Option<usize>, anchor: [f32; 4]) {
    let (at, all, link) = ST.with(|s| {
        let s = s.borrow();
        let time = row.filter(|_| s.state == 1).and_then(|i| s.times.get(i));
        let at = time.map(|t| t - (s.offset_ms + global_offset()) as f64 / 1000.0);
        let own = crate::player::now_playing::video_id(&s.id) && s.track["upload"].is_null();
        let link = at.filter(|_| own).map(|at| crate::menus::track_menu::link(&s.id, Some(at)));
        (at, s.texts(), link)
    });
    let line = row.and_then(|i| all.get(i)).filter(|l| !l.trim().is_empty()).cloned();
    let item = |key: &str, label: String| crate::menus::track_menu::item(key, "", label);
    let mut items = Vec::new();
    if line.is_some() {
        items.push(item("line", tr("lyricsCopyLine")));
    }
    if let Some(at) = at.filter(|_| link.is_some()) {
        items.push(item("link", tr("ctxCopyLinkAt").replace("{time}", &crate::menus::track_menu::clock(at))));
    }
    items.push(item("all", tr("lyricsCopyAll")));
    if line.is_some() {
        items.push(item("share", tr("shareCard")));
    }
    crate::menus::popup_menu::open(w, "lyrics-copy", anchor, items, move |w, key| {
        if key == "share" {
            return crate::dialogs::form_dialog::share(w, line.as_deref().unwrap_or_default());
        }
        if key == "link" {
            return crate::views::collection::copy_link(link.as_deref().unwrap_or_default());
        }
        let text = if key == "line" { line.clone().unwrap_or_default() } else { all.join("\n") };
        crate::settings::copy(&text, "nameCopied");
    });
}

pub fn on_tick(w: &AppWindow, track: &Value) {
    let id = track["id"].as_str().unwrap_or("").to_string();
    if ST.with(|s| s.borrow().id != id) {
        ST.with(|s| s.borrow_mut().provider = song_source(&id));
        load(w, track, id);
    }
    sync(w);
}

pub fn view_changed(w: &AppWindow) {
    if w.global::<Nav>().get_tab() != "player" {
        if crate::menus::popup_menu::is_open("lyrics") {
            crate::menus::popup_menu::close(w);
        }
        ST.with(|s| s.borrow_mut().area = [0.0; 4]);
        rebuild(w);
    }
}

pub fn sources_changed() {
    let (track, id) = ST.with(|s| {
        let s = s.borrow();
        (s.track.clone(), s.id.clone())
    });
    if !id.is_empty() {
        with_window(|w| load(w, &track, id));
    }
}

fn load(w: &AppWindow, track: &Value, id: String) {
    ASKED.set(None);
    let gen = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.id = id.clone();
        s.track = track.clone();
        s.gen += 1;
        s.state = 0;
        s.times.clear();
        s.lines.clear();
        s.plain.clear();
        s.roman = None;
        s.trans = None;
        s.ruby = None;
        s.timing.clear();
        s.idx = None;
        s.last = None;
        s.asking = false;
        s.offset_ms = song_offset(&id);
        s.gen
    });
    show_offset(w, ST.with(|s| s.borrow().offset_ms));
    let l = w.global::<Lyrics>();
    l.set_state(if id.is_empty() { 3 } else { 0 });
    l.set_asking(false);
    let (title, artist) = zenith_player_lib::lyrics::fixed_names(&id);
    let pick = |fix: Option<String>, k: &str| {
        fix.filter(|v| !v.is_empty())
            .unwrap_or_else(|| track[k].as_str().unwrap_or("").to_string())
    };
    l.set_search_title(pick(title, "title").into());
    l.set_search_artist(pick(artist, "artist").into());
    l.set_hint("".into());
    show_title(w);
    rebuild(w);
    if zp::live_radio::is_id(&id) {
        ST.with(|s| s.borrow_mut().state = 3);
        l.set_state(4);
    } else if !id.is_empty() {
        fetch(track.clone(), gen, 0);
    }
}

fn show_title(w: &AppWindow) {
    let t = zp::i18n::current();
    let (selected, shown, from) = ST.with(|s| {
        let s = s.borrow();
        let shown = s
            .last
            .as_ref()
            .filter(|_| s.state != 0)
            .map(|r| r.provider.clone())
            .filter(|p| !p.is_empty() && p != "Auto");
        let from = s.last.as_ref().and_then(|r| r.upgraded_from.clone());
        (s.provider.clone(), shown, from)
    });
    let name = |p: &str| match p {
        "File" => t.get("lyricsFromFile").to_string(),
        studio::MINE => t.get("studioMine").to_string(),
        _ => p.to_string(),
    };
    let title = match &shown {
        Some(p) => name(p),
        None if selected == "Auto" || selected.is_empty() => t.get("lyrics").to_string(),
        None => name(&selected),
    };
    let top = zenith_player_lib::lyrics::source_order()
        .0
        .into_iter()
        .next();
    let l = w.global::<Lyrics>();
    l.set_star(shown.is_some() && shown == top);
    let caption = shown
        .and(from)
        .map(|f| t.get("lyricsSwitchedFrom").replace("{from}", &f))
        .unwrap_or_default();
    l.set_caption(caption.into());
    if crate::menus::popup_menu::is_open("lyrics") {
        crate::menus::popup_menu::update(w, "lyrics", source_items());
    }
    if l.get_provider() != title.as_str() {
        l.set_provider(title.into());
        l.set_title_in(false);
        Timer::single_shot(Duration::ZERO, || {
            with_window(|w| w.global::<Lyrics>().set_title_in(true))
        });
    }
}

fn source_items() -> Vec<crate::ui::MenuItem> {
    let t = zp::i18n::current();
    let (order, enabled) = zenith_player_lib::lyrics::source_order();
    let top = order.first().cloned();
    let (selected, state, last) = ST.with(|s| {
        let s = s.borrow();
        (s.provider.clone(), s.state, s.last.clone())
    });
    let shown = last
        .as_ref()
        .filter(|_| state != 0)
        .map(|r| r.provider.clone())
        .filter(|p| !p.is_empty() && p != "Auto");
    let own = last.as_ref().is_some_and(|r| r.own_file);
    let mine = shown.as_deref() == Some(studio::MINE);
    let shown = shown.map(|p| if mine { "File".into() } else { p });
    let failures = last.and_then(|r| r.failures).unwrap_or_default();
    let mut providers = vec!["Auto".to_string()];
    if own {
        providers.push("File".into());
    }
    providers.extend(enabled);
    let section = zp::i18n::upper(t.get("lyricsSources"));
    let mut items: Vec<crate::ui::MenuItem> = providers
        .iter()
        .map(|p| {
            let reason = failures.iter().find(|f| &f.provider == p);
            let hint: Vec<String> = [
                (Some(p) == top.as_ref()).then(|| t.get("lyricsSourceTop").to_string()),
                (selected == "Auto" && Some(p) == shown.as_ref())
                    .then(|| t.get("lyricsInUse").to_string()),
                reason.map(|f| zenith_player_lib::lyrics::reason_text(&f.reason)),
            ]
            .into_iter()
            .flatten()
            .collect();
            crate::ui::MenuItem {
                key: p.into(),
                section: section.clone().into(),
                label: match p.as_str() {
                    "File" if mine => t.get("studioMine"),
                    "File" => t.get("lyricsFromFile"),
                    _ => p,
                }
                .into(),
                hint: hint.join(" • ").into(),
                mark: &selected == p,
                danger: false,
            }
        })
        .collect();
    items.push(crate::ui::MenuItem {
        key: "search".into(),
        section: zp::i18n::upper(t.get("lyricsWrong")).into(),
        label: t.get("lyricsSearch").into(),
        hint: "".into(),
        mark: false,
        danger: false,
    });
    items.push(crate::ui::MenuItem {
        key: "edit".into(),
        section: zp::i18n::upper(t.get("lyricsWrong")).into(),
        label: t.get("studioTitle").into(),
        ..Default::default()
    });
    items
}

pub fn rewritten(w: &AppWindow, track: &Value) {
    let id = track["id"].as_str().unwrap_or("").to_string();
    save_fix(&id, "source", None);
    zenith_player_lib::lyrics::lyrics_clear_cache();
    if ST.with(|s| s.borrow().id == id) {
        ST.with(|s| s.borrow_mut().provider = "Auto".into());
        load(w, track, id);
    }
}

fn sources(w: &AppWindow, anchor: [f32; 4]) {
    if crate::menus::popup_menu::is_open("lyrics") {
        return crate::menus::popup_menu::close(w);
    }
    crate::menus::popup_menu::open(w, "lyrics", anchor, source_items(), |w, key| {
        if key == "search" {
            ST.with(|s| s.borrow_mut().asking = true);
            w.global::<Lyrics>().set_asking(true);
            rebuild(w);
            return;
        }
        if key == "edit" {
            let (track, last) = ST.with(|s| (s.borrow().track.clone(), s.borrow().last.clone()));
            let shown = last.map(|r| studio::from_shown(&r)).unwrap_or_default();
            return crate::lyrics::editor::open(w, track, shown);
        }
        let (track, id) = ST.with(|s| {
            let mut s = s.borrow_mut();
            s.provider = key.to_string();
            (s.track.clone(), s.id.clone())
        });
        save_fix(&id, "source", (key != "Auto").then(|| json!(key)));
        load(w, &track, id);
    });
}

fn fetch(track: Value, gen: u64, tries: u32) {
    let provider = ST.with(|s| s.borrow().provider.clone());
    let provider = Some(provider).filter(|p| !p.is_empty());
    zp::rt::spawn(async move {
        let notify = (tries == 0).then(|| -> zenith_player_lib::lyrics::OnUpdate {
            std::sync::Arc::new(move |r| {
                let _ = slint::invoke_from_event_loop(move || early(gen, r));
            })
        });
        let res = zenith_player_lib::lyrics::lyrics_native(track.clone(), provider, notify).await;
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|s| s.borrow().gen) != gen {
                return;
            }
            let lost = res.as_ref().map_or(true, |r| r.unreachable);
            if tries == 0 || !lost {
                apply(gen, res);
            }
            if lost && tries < RETRY_TRIES {
                slint::Timer::single_shot(RETRY_EVERY, move || {
                    if ST.with(|s| s.borrow().gen) == gen {
                        fetch(track, gen, tries + 1);
                    }
                });
            }
        });
    });
}

fn early(gen: u64, r: zenith_player_lib::lyrics::LyricsResult) {
    if r.synced.as_ref().is_some_and(|l| !l.is_empty()) || ST.with(|s| s.borrow().state) != 0 {
        return apply(gen, Ok(r));
    }
    slint::Timer::single_shot(Duration::from_millis(600), move || {
        if ST.with(|s| s.borrow().gen == gen && s.borrow().state == 0) {
            apply(gen, Ok(r));
        }
    });
}

fn apply(gen: u64, res: Result<zenith_player_lib::lyrics::LyricsResult, String>) {
    if ST.with(|s| s.borrow().gen) != gen {
        return;
    }
    let (state, hint, same) = match &res {
        Ok(r) => {
            let from: Vec<_> = r.synced.iter().flatten().collect();
            let synced = crate::lyrics::karaoke::with_breaks(
                from.iter().map(|l| (l.time, l.text.clone(), l.words.clone().unwrap_or_default())).collect(),
            );
            let timing = crate::lyrics::karaoke::timings(&synced);
            let intro = synced.len() - from.len();
            let lines: Vec<Verse> = synced
                .iter()
                .enumerate()
                .map(|(i, (_, text, _))| {
                    let l = i.checked_sub(intro).map(|i| from[i]);
                    Verse {
                        text: text.clone(),
                        bg: l.and_then(|l| l.bg.clone()).filter(|b| !b.is_empty()),
                        bg_words: l.and_then(|l| l.bg_words.clone()).unwrap_or_default(),
                        right: l.is_some_and(|l| l.right),
                        ..Verse::default()
                    }
                })
                .collect();
            let plain: Vec<String> = r
                .text
                .as_deref()
                .unwrap_or("")
                .lines()
                .map(Into::into)
                .collect();
            let sung = synced.iter().map(|l| l.1.as_str());
            crate::appearance::lyrics_script(sung.chain(plain.iter().map(String::as_str)));
            let state = if !synced.is_empty() {
                1
            } else if plain.iter().any(|l| !l.trim().is_empty()) {
                2
            } else {
                3
            };
            let times: Vec<f64> = synced.iter().map(|l| l.0).collect();
            let same = ST.with(|s| {
                let mut s = s.borrow_mut();
                let same = (s.state, &s.times, &s.lines, &s.plain, &s.timing) == (state, &times, &lines, &plain, &timing);
                let before = s.texts();
                s.state = state;
                s.last = Some(r.clone());
                s.times = times;
                s.lines = lines;
                s.plain = plain;
                s.timing = timing;
                if s.texts() != before {
                    s.roman = None;
                    s.trans = None;
                    s.ruby = None;
                }
                same
            });
            want(Extra::Roman, 0);
            want(Extra::Trans, 0);
            want(Extra::Ruby, 0);
            let offline = r.failures.as_ref().and_then(|f| f.first());
            let asked = ST.with(|s| s.borrow().provider.clone());
            let hint = match offline.filter(|_| r.unreachable) {
                Some(f) => zenith_player_lib::lyrics::reason_text(&f.reason),
                None if state == 3 && !matches!(asked.as_str(), "" | "Auto") => {
                    tr("lyricsSourceNone").replace("{name}", &asked)
                }
                None => String::new(),
            };
            (state, hint, same)
        }
        Err(e) => {
            zp::diag::warn(format!("[app] lyrics: {e}"));
            ST.with(|s| s.borrow_mut().state = 3);
            (3, String::new(), false)
        }
    };
    with_window(|w| {
        let l = w.global::<Lyrics>();
        let area = ST.with(|s| s.borrow().area);
        let still = l.get_state() == state || crate::graphics::page_transition::running();
        let show = move |w: &AppWindow| {
            show_title(w);
            let l = w.global::<Lyrics>();
            l.set_state(state);
            l.set_hint(hint.into());
            if !same {
                show_lines(w);
            }
            sync(w);
        };
        if !still && crate::player::cinema_mode::on() {
            crate::graphics::page_transition::all(w);
        } else if !still && area[2] > 0.0 {
            let w = w.as_weak();
            let current = move || ST.with(|s| (s.borrow().gen, s.borrow().state) == (gen, state));
            return between_frames(move || {
                let Some(w) = w.upgrade().filter(|_| current()) else { return };
                w.global::<Lyrics>().set_state(-1);
                if state == 1 {
                    return after_frame(&w, move |w| {
                        if current() {
                            show(w);
                        }
                    });
                }
                crate::graphics::page_transition::under(&w, area, crate::graphics::page_transition::Kind::Fade, move |w| {
                    if current() {
                        show(w);
                    }
                });
            });
        }
        show(w);
    });
}

fn search(w: &AppWindow, title: &str, artist: &str) {
    let cut = |v: &str| v.trim().chars().take(200).collect::<String>();
    let (title, artist) = (cut(title), cut(artist));
    let (title, artist) = (title.as_str(), artist.as_str());
    if title.is_empty() {
        return;
    }
    let (id, track) = ST.with(|s| (s.borrow().id.clone(), s.borrow().track.clone()));
    if id.is_empty() {
        return;
    }
    let differs = |v: &str, k: &str| (track[k].as_str() != Some(v)).then(|| json!(v));
    save_fix(&id, "title", differs(title, "title"));
    save_fix(&id, "artist", differs(artist, "artist"));
    zenith_player_lib::lyrics::lyrics_clear_cache();
    load(w, &track, id);
}

fn clock(snap: &na::Snapshot) -> (f64, f64) {
    let offset = ST.with(|s| s.borrow().offset_ms) + global_offset();
    let (rate, late) = match zp::cast_live() {
        Some(_) => (1.0, 0.0),
        None => (na::playback_rate(), na::output_latency()),
    };
    let t = headless::shown_position(snap) + offset as f64 / 1000.0 - late * rate;
    (t, if !snap.paused && snap.has_source { rate } else { 0.0 })
}

#[derive(Default, Clone, PartialEq)]
pub struct MiniLines {
    pub id: String,
    pub state: i32,
    pub idx: Option<usize>,
    pub prev: String,
    pub cur: String,
    pub next: String,
    pub plain: String,
    pub roman: String,
    pub trans: String,
    pub timing: crate::lyrics::karaoke::Timing,
}

pub fn mini_lines() -> (MiniLines, f64, f64) {
    let (t, rate) = clock(&headless::shown_snapshot());
    let lines = ST.with(|s| {
        let s = s.borrow();
        let idx = (s.state == 1).then(|| active_index(&s.times, t)).flatten();
        let line = |i: usize| s.latin(i).or_else(|| s.lines.get(i).map(|v| v.text.clone())).unwrap_or_default();
        let at = |i: Option<usize>| i.filter(|&i| s.latin(i).is_none()).and_then(|i| s.extra(Extra::Roman, i));
        MiniLines {
            id: s.id.clone(),
            state: s.state,
            idx,
            prev: idx.and_then(|i| i.checked_sub(1)).map(line).unwrap_or_default(),
            cur: idx.map(line).unwrap_or_default(),
            next: line(idx.map_or(0, |i| i + 1)),
            plain: if s.state == 2 { s.plain.join("\n") } else { String::new() },
            roman: at(idx).unwrap_or_default(),
            trans: idx.and_then(|i| s.extra(Extra::Trans, i)).unwrap_or_default(),
            timing: idx.map(|i| s.timing_of(i)).unwrap_or_default(),
        }
    });
    (lines, t, rate)
}

pub fn clock_of(lines: &MiniLines) -> Option<(f64, f64)> {
    let now = clock(&headless::shown_snapshot());
    ST.with(|s| {
        let s = s.borrow();
        (s.id == lines.id && s.state == lines.state && active_index(&s.times, now.0) == lines.idx).then_some(now)
    })
}

fn sync(w: &AppWindow) {
    let snap = headless::shown_snapshot();
    let (t, rate) = clock(&snap);
    let (idx, changed, next) = ST.with(|s| {
        let mut s = s.borrow_mut();
        let idx = active_index(&s.times, t);
        let changed = idx != s.idx;
        s.idx = idx;
        (idx, changed, until_change(&s.times, t, idx))
    });
    if !crate::engine::visible() && ST.with(|s| s.borrow().rail.is_some()) {
        rebuild(w);
    }
    with_rail(w, |r, _| {
        r.set_clock(t, rate)?;
        if changed {
            r.set_active(idx)?;
        }
        Ok(())
    });
    crate::window::mini_player::lyrics_tick();
    crate::lyrics::desktop_overlay::lyrics_tick();
    let playing = !snap.paused && snap.has_source;
    let weak = w.as_weak();
    NEXT.with(|timer| match next.filter(|_| playing) {
        Some(secs) => timer.start(
            TimerMode::SingleShot,
            Duration::from_secs_f64(secs + 0.005),
            move || {
                if let Some(w) = weak.upgrade() {
                    sync(&w);
                }
            },
        ),
        None => timer.stop(),
    });
}

fn guarded(w: &AppWindow, f: impl FnOnce()) {
    if BUSY.with(|b| b.replace(true)) {
        AGAIN.with(|a| a.set(true));
        return;
    }
    f();
    while AGAIN.with(|a| a.replace(false)) {
        build(w);
    }
    BUSY.with(|b| b.set(false));
}

fn rebuild_after_frame(w: &AppWindow) {
    #[cfg(windows)]
    if let Some(h) = crate::window::native_frame::hwnd_of(w) {
        i_slint_backend_winit::after_build(h.0 as isize, || {
            between_frames(|| with_window(rebuild));
        });
        return w.window().request_redraw();
    }
    rebuild(w);
}

fn rebuild(w: &AppWindow) {
    guarded(w, || build(w));
}

fn with_rail(
    w: &AppWindow,
    f: impl FnOnce(&mut crate::lyrics::scroller_windows::Rail, f32) -> crate::lyrics::scroller_windows::Result<()>,
) {
    let k = w.window().scale_factor();
    guarded(w, || {
        let Some(mut r) = ST.with(|s| s.borrow_mut().rail.take()) else {
            return;
        };
        let hover = ST.with(|s| s.borrow().hover_y).filter(|_| !crate::player::cinema_mode::resting()).map(|y| y * k);
        if let Err(e) = f(&mut r, k).and_then(|_| r.hover(hover)) {
            zp::diag::warn(format!("[app] lyric rail: {e}"));
        }
        #[cfg(windows)]
        if std::mem::take(&mut r.late) {
            draw_rest();
        }
        ST.with(|s| s.borrow_mut().rail = Some(r));
    });
    thumb(w);
}

fn rail_rect(w: &AppWindow, area: [f32; 4]) -> [f32; 4] {
    let k = w.window().scale_factor();
    let width = (area[2] - 2.0).max(1.0) * k;
    [crate::graphics::layers::flip_x(w.window(), (area[0] - 4.0) * k, width), area[1] * k, width, area[3] * k]
}

fn build(w: &AppWindow) {
    let (area, state, asking) = ST.with(|s| {
        let s = s.borrow();
        (s.area, s.state, s.asking)
    });
    let old = ST.with(|s| s.borrow_mut().rail.take());
    w.global::<Lyrics>().set_thumb_h(0.0);
    if area[2] <= 0.0 || area[3] <= 0.0 || state != 1 || asking || HOLD.get() || !crate::engine::visible() {
        let Some(old) = old else { return };
        if state == 0 && area[2] > 0.0 && !HOLD.get() && crate::graphics::page_transition::allowed(w) {
            let _ = old.leave();
        } else {
            drop(old);
        }
        return crate::lyrics::scroller_windows::flush();
    }
    #[cfg(windows)]
    let was = old.and_then(|mut o| if o.waits { o.was.take() } else { Some(Box::new(o)) });
    #[cfg(not(windows))]
    let fresh = old.is_none();
    #[cfg(not(windows))]
    drop(old);
    let k = w.window().scale_factor();
    let theme = w.global::<Theme>();
    let rgb = |c: slint::Color| [c.red(), c.green(), c.blue()];
    let unit = |c: slint::Color| {
        [
            c.red() as f32 / 255.0,
            c.green() as f32 / 255.0,
            c.blue() as f32 / 255.0,
        ]
    };
    let stage = crate::player::cinema_mode::stage();
    let karaoke = prefs::value("zenith_light_lyrics").as_deref() != Some("1");
    let light = if stage { theme.get_ink() } else { theme.get_accent_2() };
    let lit = w.global::<Lyrics>().get_lit();
    let accent = unit(if lit { theme.get_lamp() } else { light });
    let style = crate::lyrics::line_layout::Style {
        family: theme.get_lyrics_font(),
        font: font(size(w), 0.0215, 18.0, 26.0, page(w, area)),
        boost: theme.get_text_boost().max(if stage { 0.5 } else if lit { 0.3 } else { 0.0 }),
        text: rgb(if lit { theme.get_lamp_soft() } else { theme.get_text_strong() }),
        ink: if lit { accent } else { unit(theme.get_ink()) },
        glow: [accent[0], accent[1], accent[2], if stage { 0.16 } else { 0.28 }],
        shade: theme.get_shade(),
        karaoke,
        haze: stage && karaoke,
        glows: theme.get_skin() != "pixel",
        dim: (theme.get_skin() == "contrast").then_some(0.75),
    };
    let rect = rail_rect(w, area);
    let (lines, timing, idx) = ST.with(|s| {
        let s = s.borrow();
        (s.verses(), (0..s.timing.len()).map(|i| s.timing_of(i)).collect(), s.idx)
    });
    let (t, rate) = clock(&headless::shown_snapshot());
    #[cfg(windows)]
    let steps = was.as_ref().is_none_or(|o| o.same_ink(&style));
    let rail = crate::lyrics::scroller_windows::Rail::open(w, rect, k, style).and_then(|mut r| {
        r.set_clock(t, rate)?;
        #[cfg(windows)]
        if steps {
            r.lay(lines, timing, idx)?;
            r.was = was;
            draw_rest();
            return Ok(r);
        }
        #[cfg(windows)]
        drop(was);
        r.set_lines(lines, timing, idx)?;
        #[cfg(not(windows))]
        if fresh {
            r.enter()?;
        }
        Ok(r)
    });
    match rail {
        Ok(r) => ST.with(|s| s.borrow_mut().rail = Some(r)),
        Err(e) => {
            crate::lyrics::scroller_windows::flush();
            zp::diag::warn(format!("[app] lyric rail: {e}"));
        }
    }
    thumb(w);
}

pub fn after_frame(w: &AppWindow, f: impl FnOnce(&AppWindow) + 'static) {
    #[cfg(windows)]
    if let Some(h) = crate::window::native_frame::hwnd_of(w).filter(|_| crate::engine::visible()) {
        let weak = w.as_weak();
        i_slint_backend_winit::after_frame(h.0 as isize, move || {
            if let Some(w) = weak.upgrade() {
                f(&w);
            }
        });
        return w.window().request_redraw();
    }
    f(w)
}

pub fn between_frames(f: impl FnOnce() + 'static) {
    #[cfg(not(windows))]
    f();
    #[cfg(windows)]
    {
        let waiting = JOBS.try_with(|j| {
            j.borrow_mut().push_back(Box::new(f));
            j.borrow().len()
        });
        if waiting == Ok(1) {
            next_job();
        }
    }
}

#[cfg(windows)]
type Job = Box<dyn FnOnce()>;
#[cfg(windows)]
thread_local!(static JOBS: RefCell<std::collections::VecDeque<Job>> = RefCell::default());

#[cfg(windows)]
fn next_job() {
    const ROOM: Duration = Duration::from_millis(2);
    let run = || {
        let (f, more) = JOBS.with_borrow_mut(|j| (j.pop_front(), !j.is_empty()));
        if more {
            next_job();
        }
        f.into_iter().for_each(|f| f());
    };
    let drawn = move || match i_slint_backend_winit::frame_due() {
        true => Timer::single_shot(Duration::ZERO, run),
        false => run(),
    };
    Timer::single_shot(Duration::ZERO, move || {
        let soon = slint::platform::duration_until_next_timer_update().filter(|d| *d < ROOM);
        match soon.filter(|_| !i_slint_backend_winit::frame_due()) {
            Some(d) => Timer::single_shot(d, drawn),
            None => drawn(),
        }
    });
}

#[cfg(windows)]
pub fn draw_rest() {
    thread_local!(static ASKED: Cell<bool> = const { Cell::new(false) });
    if ASKED.replace(true) {
        return;
    }
    between_frames(|| {
        ASKED.set(false);
        let mut left = false;
        with_window(|w| {
            with_rail(w, |r, _| {
                left = r.draw_next()?;
                Ok(())
            })
        });
        if left {
            draw_rest();
        }
    });
}

fn thumb(w: &AppWindow) {
    let k = w.window().scale_factor();
    let (total, top, h) = ST.with(|s| {
        let s = s.borrow();
        let (total, top) = s.rail.as_ref().map_or((0.0, 0.0), |r| r.extent());
        (total / k, top / k, s.area[3])
    });
    let l = w.global::<Lyrics>();
    if total <= h + 0.5 || h <= 0.0 {
        l.set_thumb_h(0.0);
        return;
    }
    l.set_thumb_h(h * h / total);
    l.set_thumb_y(top * h / total);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_line_follows_lrc_times_like_the_web() {
        let t = [1.0, 2.0, 2.0, 5.0];
        assert_eq!(active_index(&t, 0.5), None);
        assert_eq!(active_index(&t, 0.9), Some(0), "120 ms wcześniej");
        assert_eq!(
            active_index(&t, 2.5),
            Some(1),
            "równe czasy: pierwszy z nich"
        );
        assert_eq!(active_index(&t, 9.0), Some(3));
        let next = until_change(&t, 2.5, Some(1)).unwrap();
        assert!((next - 2.38).abs() < 1e-9);
        assert_eq!(until_change(&t, 9.0, Some(3)), None);
        assert_eq!(offset_text(0, "en"), "0.0 s");
        assert_eq!(offset_text(-500, "pl"), "-0,5 s");
        assert_eq!(offset_text(1500, "en"), "+1.5 s");
    }

    #[cfg(windows)]
    #[test]
    fn jobs_run_one_per_turn_and_never_right_before_a_frame() {
        let ran = std::rc::Rc::new(Cell::new(0));
        let job = || {
            let ran = ran.clone();
            between_frames(move || ran.set(ran.get() + 1));
        };
        let turn = slint::platform::update_timers_and_animations;
        let frame = Timer::default();
        frame.start(TimerMode::Repeated, Duration::from_millis(4), || {});
        job();
        job();
        turn();
        assert_eq!(ran.get(), 1);
        turn();
        assert_eq!(ran.get(), 2);
        frame.start(TimerMode::Repeated, Duration::from_millis(1), || {});
        job();
        turn();
        turn();
        assert_eq!(ran.get(), 2, "klatka za 1 ms");
    }
}
