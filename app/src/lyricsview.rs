// Tekst w widoku „Co gra”: pobranie przez silnik, aktywny wiersz z pozycji odtwarzania i szyna na warstwach (Windows).
use crate::ui::{AppWindow, Lyrics, Nav, PlainLine, Theme};
use serde_json::{json, Value};
use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::time::Duration;
use zenith_player_lib as zp;
use zenith_player_lib::native_audio::{self as na, headless};
use zenith_player_lib::prefs;

/// Wiersz wchodzi ~120 ms przed znacznikiem LRC (LEAD_S z lyrics/active.ts).
const LEAD_S: f64 = 0.12;
/// Przesunięcie jednego utworu jak w LyricsTools.tsx: krok 0,5 s, najwyżej ±30 s.
const STEP_MS: i64 = 500;
const LIMIT_MS: i64 = 30_000;
const SCALE_MIN: i32 = 80;
const SCALE_MAX: i32 = 180;
const SCALE_KEY: &str = "zenith_lyrics_scale";
const FIXES_KEY: &str = "zenith_lyrics_fixes";
/// Wspólne przesunięcie z ustawień nakładki, ±3 s (LYRICS_SYNC_OFFSET_*).
const OFFSET_KEY: &str = "zenith_lyrics_sync_offset_ms";
/// retryUnreachable: co 15 s przez 10 minut.
const RETRY_EVERY: std::time::Duration = std::time::Duration::from_secs(15);
const RETRY_TRIES: u32 = 40;
/// useLyricsExtras: nieudane latynizacja albo tłumaczenie wracają 3 razy co 5 s.
const EXTRA_RETRY: Duration = Duration::from_secs(5);
const EXTRA_TRIES: u32 = 3;

/// Wiersz z czasami jak w SyncedLyricsRail: pod nim latynizacja, tłumaczenie i chórki, drugi głos po prawej.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Verse {
    pub text: String,
    pub roman: Option<String>,
    pub trans: Option<String>,
    pub bg: Option<String>,
    pub right: bool,
    /// kawałki tekstu z czytaniem nad kanji; wtedy `text` to ich złączenie
    pub ruby: Option<Ruby>,
}

/// RubyText: (tekst, czytanie) — czytanie mają tylko kawałki z kanji.
pub type Ruby = Vec<(String, Option<String>)>;

/// wantsFurigana: kana nad kanji ma sens tylko w japońskim tekście, a samo kanji bez kany to zwykle chiński.
fn wants_furigana(lines: &[String]) -> bool {
    let has = |f: fn(char) -> bool| lines.iter().any(|l| l.chars().any(f));
    let kana = |c| matches!(c, '\u{3040}'..='\u{30ff}' | '\u{31f0}'..='\u{31ff}' | '\u{ff66}'..='\u{ff9f}');
    let han = |c| matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}');
    has(kana) && has(han)
}

#[derive(Clone, Copy, Debug)]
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

/// getActiveLyricIndex: ostatni wiersz, którego czas minął; przy równych czasach pierwszy z nich.
pub fn active_index(times: &[f64], t: f64) -> Option<usize> {
    let t = t + LEAD_S;
    let mut idx = times.iter().rposition(|&x| t >= x)?;
    while idx > 0 && times[idx - 1] == times[idx] {
        idx -= 1;
    }
    Some(idx)
}

/// secondsUntilLyricChange: ile sekund do wejścia kolejnego wiersza.
pub fn until_change(times: &[f64], t: f64, idx: Option<usize>) -> Option<f64> {
    let t = t + LEAD_S;
    let mut j = idx.map_or(0, |i| i + 1);
    while j < times.len() && times[j] <= t {
        j += 1;
    }
    times.get(j).map(|x| (x - t).max(0.0))
}

/// Liczba jak Intl.NumberFormat z signDisplay: 'exceptZero' i jednym miejscem po przecinku.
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
    // wiersze zwykłego tekstu (stan 2)
    plain: Vec<String>,
    // wyniki silnika na wiersz pokazanego tekstu; tłumaczenie z językiem, na który szło
    roman: Option<Vec<Option<String>>>,
    trans: Option<(String, Vec<Option<String>>)>,
    ruby: Option<Vec<Option<Ruby>>>,
    timing: Vec<crate::karaoke::Timing>,
    idx: Option<usize>,
    track: Value,
    // źródło wybrane w menu („Auto” albo nazwa); nowy utwór wraca do „Auto” jak w usePlayback
    provider: String,
    // ostatni wynik do menu źródeł: źródło, powody porażek, własny plik, podmiana
    last: Option<zenith_player_lib::lyrics::LyricsResult>,
    // LyricsSearch otwarty na żądanie nad istniejącym tekstem
    asking: bool,
    // prostokąt szyny w px logicznych okna; szerokość 0 to brak szyny
    area: [f32; 4],
    offset_ms: i64,
    // mysz nad szyną w px logicznych od jej górnej krawędzi; po przewinięciu pod nią jest inny wiersz
    #[cfg_attr(not(windows), allow(dead_code))]
    hover_y: Option<f32>,
    #[cfg(windows)]
    rail: Option<crate::lyrics::Rail>,
}

thread_local! {
    static ST: RefCell<St> = RefCell::new(St::default());
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::new(slint::Weak::default());
    static NEXT: Timer = Timer::default();
    #[cfg(windows)]
    static BUSY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    #[cfg(windows)]
    static AGAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl St {
    /// Teksty wierszy, które widać: z czasami albo zwykłe.
    fn texts(&self) -> Vec<String> {
        match self.state {
            1 => self.lines.iter().map(|v| v.text.clone()).collect(),
            2 => self.plain.clone(),
            _ => Vec::new(),
        }
    }

    /// Wynik dla wiersza `i`, jeśli przełącznik jest włączony.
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

    #[cfg_attr(not(windows), allow(dead_code))]
    fn verses(&self) -> Vec<Verse> {
        let mut out = self.lines.clone();
        for (i, v) in out.iter_mut().enumerate() {
            v.roman = self.extra(Extra::Roman, i);
            v.trans = self.extra(Extra::Trans, i);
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

/// --font-size w px razy --lyrics-scale; tryb kinowy ma clamp(24px, 2.9vw, 64px) zamiast zwykłego.
fn font(vw: f32, k: f32, min: f32, max: f32) -> f32 {
    let base = if crate::cinema::on() { (vw * 0.029).clamp(24.0, 64.0) } else { (vw * k).clamp(min, max) };
    base * scale_pct() as f32 / 100.0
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

/// saveLyricsFix: najnowsza poprawka z przodu, najwyżej 300, pusta znika.
fn save_song_offset(id: &str, ms: i64) {
    save_fix(id, "offsetMs", (ms != 0).then(|| json!(ms)));
}

/// saveLyricsFix: None usuwa pole; wpis bez żadnej wartości znika, najnowszy idzie na początek.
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
        let plain = ST.with(|s| {
            let mut s = s.borrow_mut();
            let wider = s.area[2] != width;
            s.area = [x, y, width, height];
            wider && s.state == 2 && s.ruby.is_some()
        });
        // kana zwykłego tekstu to obrazy w szerokości kolumny
        with_window(if plain { show_lines } else { rebuild });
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
    #[cfg(windows)]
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

/// Nakładka albo drugi ekran włączone z ustawień lub krzyżykiem: przyciski w narzędziach tekstu.
pub fn tools_changed() {
    with_window(|w| show_extras(&w.global::<Lyrics>()));
}

/// useLyricsExtras: brakujący wynik dla pokazanego tekstu, jeśli przełącznik jest włączony.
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
        return;
    };
    zp::rt::spawn(async move {
        let res = match kind {
            Extra::Roman => zp::romanize_lyrics(lines).await.map(Got::Lines),
            Extra::Trans => zp::translate_lyrics(lines, lang.clone())
                .await
                .map(Got::Lines),
            Extra::Ruby => zp::furigana_lyrics(lines).await.map(Got::Ruby),
        };
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|s| s.borrow().gen) != gen {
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
                    with_window(show_lines);
                }
                Err(e) => {
                    zp::diag::warn(format!("[native] lyrics {kind:?}: {e}"));
                    if tries < EXTRA_TRIES {
                        Timer::single_shot(EXTRA_RETRY, move || {
                            if ST.with(|s| s.borrow().gen) == gen {
                                want(kind, tries + 1);
                            }
                        });
                    }
                }
            }
        });
    });
}

/// Zwykły tekst z podpisami i szyna od nowa, gdy zmieniły się wiersze albo ich podpisy.
/// Tryb kinowy zmienia rozmiar tekstu bez zmiany skali.
pub fn restyle(w: &AppWindow) {
    show_lines(w);
}

fn show_lines(w: &AppWindow) {
    let (lines, subs) = ST.with(|s| {
        let s = s.borrow();
        let mut ruby = plain_ruby(w, &s).into_iter();
        let lines: Vec<PlainLine> = s
            .plain
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let (ruby, pad) = ruby.next().flatten().unzip();
                PlainLine {
                    text: t.into(),
                    roman: s.extra(Extra::Roman, i).unwrap_or_default().into(),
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

/// Zwykły tekst z kaną (PlainLyrics → RubyText): wiersze z czytaniami jako obrazy z zapasem u góry w px
/// logicznych, bo Slint nie ma ruby; styl jak lista zwykłego tekstu w playerview.slint.
fn plain_ruby(w: &AppWindow, s: &St) -> Vec<Option<(slint::Image, f32)>> {
    let width = s.area[2];
    if s.state != 2 || width <= 0.0 || (0..s.plain.len()).all(|i| s.ruby(i).is_none()) {
        return Vec::new();
    }
    let k = w.window().scale_factor();
    let p = match crate::paint::Painter::new(k) {
        Ok(p) => p,
        Err(e) => {
            zp::diag::warn(format!("[native] kana: {e}"));
            return Vec::new();
        }
    };
    let theme = w.global::<Theme>();
    let vw = w.window().size().to_logical(k).width;
    let fs = font(vw, 0.02, 17.0, 24.0);
    let ink = theme.get_text_primary();
    let t = &p.tile;
    t.set_family(theme.get_lyrics_font());
    (0..s.plain.len())
        .map(|i| {
            let ruby = s.ruby(i)?;
            let text: String = ruby.iter().map(|p| p.0.as_str()).collect();
            let (tile, _, pad) = p.ruby(&ruby, Vec::new(), fs, ink, 1.45, || {
                t.set_text(text.into());
                t.set_font_size(fs);
                t.set_weight(560);
                t.set_tracking(-0.016);
                t.set_italic(false);
                t.set_right(false);
                t.set_lhf(1.45 / crate::paint::OUTFIT_LH);
                t.set_ink(ink);
                t.set_wrap_width(width);
                p.snapshot(width, t.get_text_height())
            });
            // nad pierwszym wierszem nie ma miejsca: lista przycina wszystko powyżej
            let pad = if i == 0 { 0.0 } else { pad as f32 / k };
            Some((crate::paint::image(&tile), pad))
        })
        .collect()
}

fn show_offset(w: &AppWindow, ms: i64) {
    let l = w.global::<Lyrics>();
    l.set_offset_text(offset_text(ms, &zenith_player_lib::innertube::native_lang()).into());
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
            want(kind, 0);
            show_lines(w);
        }
        "karaoke" => crate::vocals::toggle_vocals(),
        "overlay" => crate::settings::toggle_entry("lyrics-overlay"),
        "second-screen" => crate::settings::toggle_entry("second-screen-lyrics"),
        "manage" => w.global::<Nav>().invoke_go("settings:lyrics:lyrics-sources".into()),
        _ => {}
    }
}

/// Klik w wiersz przewija utwór na jego początek (onLyricLineClick: czas minus przesunięcie).
#[cfg(windows)]
fn pick(w: &AppWindow, y: f32) {
    let k = w.window().scale_factor();
    let hit = ST.with(|s| {
        let s = s.borrow();
        let i = s.rail.as_ref()?.row_at(y * k)?;
        Some(s.times[i] - (s.offset_ms + global_offset()) as f64 / 1000.0)
    });
    if let Some(t) = hit {
        headless::api_command(&json!({ "cmd": "seek", "value": t.max(0.0) }));
        crate::player::poke();
    }
}

#[cfg(not(windows))]
fn pick(_: &AppWindow, _: f32) {}

/// Wołane z każdego odświeżenia paska: nowy utwór pobiera tekst, pozycja wybiera wiersz.
pub fn on_tick(w: &AppWindow, track: &Value) {
    let id = track["id"].as_str().unwrap_or("").to_string();
    if ST.with(|s| s.borrow().id != id) {
        ST.with(|s| s.borrow_mut().provider = "Auto".into());
        load(w, track, id);
    }
    sync(w);
}

/// Widok się zmienił: poza „Co gra” szyna znika od razu, bez czekania na odświeżenie paska.
pub fn view_changed(w: &AppWindow) {
    if w.global::<Nav>().get_tab() != "player" {
        if crate::menu::is_open("lyrics") {
            crate::menu::close(w);
        }
        ST.with(|s| s.borrow_mut().area = [0.0; 4]);
        rebuild(w);
    }
}

/// Po zmianie źródeł w ustawieniach grający utwór pobiera tekst od nowa.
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
    // pola LyricsSearch startują z tego, czego szukano ostatnio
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
    if !id.is_empty() {
        fetch(track.clone(), gen, 0);
    }
}

/// Tytuł przycisku źródeł jak LyricsSourceBar: pokazane źródło, w trakcie pobierania „Tekst” albo wybrane.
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
    crate::menu::update(w, "lyrics", source_items());
    if l.get_provider() != title.as_str() {
        l.set_provider(title.into());
        // key={title}: nowy tytuł wchodzi od nowa, więc najpierw chowamy go bez animacji
        l.set_title_in(false);
        Timer::single_shot(Duration::ZERO, || {
            with_window(|w| w.global::<Lyrics>().set_title_in(true))
        });
    }
}

/// Pozycje menu źródeł: Auto, plik, włączone źródła z podpowiedziami, potem „Zły tekst?”.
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
    let failures = last.and_then(|r| r.failures).unwrap_or_default();
    let mut providers = vec!["Auto".to_string()];
    if own {
        providers.push("File".into());
    }
    providers.extend(enabled);
    let section = t.get("lyricsSources").to_uppercase();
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
                label: if p == "File" {
                    t.get("lyricsFromFile")
                } else {
                    p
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
        section: t.get("lyricsWrong").to_uppercase().into(),
        label: t.get("lyricsSearch").into(),
        hint: "".into(),
        mark: false,
        danger: false,
    });
    items
}

/// Klik w przycisk źródeł przełącza menu, jak przycisk PopoverMenu.
fn sources(w: &AppWindow, anchor: [f32; 4]) {
    if crate::menu::is_open("lyrics") {
        return crate::menu::close(w);
    }
    crate::menu::open(w, "lyrics", anchor, source_items(), |w, key| {
        if key == "search" {
            ST.with(|s| s.borrow_mut().asking = true);
            w.global::<Lyrics>().set_asking(true);
            rebuild(w);
            return;
        }
        let (track, id) = ST.with(|s| {
            let mut s = s.borrow_mut();
            s.provider = key.to_string();
            (s.track.clone(), s.id.clone())
        });
        load(w, &track, id);
    });
}

/// Pierwsze pytanie pokazuje też wczesne i lepsze wyniki; kolejne (retryUnreachable) czekają co 15 s na sieć.
fn fetch(track: Value, gen: u64, tries: u32) {
    let provider = ST.with(|s| s.borrow().provider.clone());
    let provider = Some(provider).filter(|p| !p.is_empty());
    zp::rt::spawn(async move {
        let notify = (tries == 0).then(|| -> zenith_player_lib::lyrics::OnUpdate {
            std::sync::Arc::new(move |r| {
                let _ = slint::invoke_from_event_loop(move || apply(gen, Ok(r)));
            })
        });
        let res = zenith_player_lib::lyrics::lyrics_native(track.clone(), provider, notify).await;
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|s| s.borrow().gen) != gen {
                return;
            }
            let lost = res.as_ref().map_or(true, |r| r.unreachable);
            // ponowienie podmienia tekst dopiero, gdy któreś źródło odpowie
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

/// Wynik na ekran, jeśli dalej dotyczy tego samego utworu.
fn apply(gen: u64, res: Result<zenith_player_lib::lyrics::LyricsResult, String>) {
    if ST.with(|s| s.borrow().gen) != gen {
        return;
    }
    let (state, hint) = match &res {
        Ok(r) => {
            let synced: Vec<crate::karaoke::Line> = r
                .synced
                .iter()
                .flatten()
                .map(|l| (l.time, l.text.clone(), l.words.clone().unwrap_or_default()))
                .collect();
            let timing = crate::karaoke::timings(&synced);
            let lines: Vec<Verse> = r
                .synced
                .iter()
                .flatten()
                .map(|l| Verse {
                    text: l.text.clone(),
                    bg: l.bg.clone().filter(|b| !b.is_empty()),
                    right: l.right,
                    ..Verse::default()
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
            ST.with(|s| {
                let mut s = s.borrow_mut();
                let before = s.texts();
                s.state = state;
                s.last = Some(r.clone());
                s.times = synced.iter().map(|l| l.0).collect();
                s.lines = lines;
                s.plain = plain;
                s.timing = timing;
                // wcześniejszy wynik z innymi wierszami ma nieaktualne podpisy
                if s.texts() != before {
                    s.roman = None;
                    s.trans = None;
                    s.ruby = None;
                }
            });
            want(Extra::Roman, 0);
            want(Extra::Trans, 0);
            want(Extra::Ruby, 0);
            let offline = r.failures.as_ref().and_then(|f| f.first());
            let hint = match offline.filter(|_| r.unreachable) {
                Some(f) => zenith_player_lib::lyrics::reason_text(&f.reason),
                None => String::new(),
            };
            (state, hint)
        }
        Err(e) => {
            zp::diag::warn(format!("[native] lyrics: {e}"));
            ST.with(|s| s.borrow_mut().state = 3);
            (3, String::new())
        }
    };
    with_window(|w| {
        let l = w.global::<Lyrics>();
        show_title(w);
        l.set_state(state);
        l.set_hint(hint.into());
        show_lines(w);
        sync(w);
    });
}

/// LyricsSearch: poprawka zostaje przy utworze, a pamięć podręczna liczy się po id, więc idzie do kosza.
fn search(w: &AppWindow, title: &str, artist: &str) {
    // maxLength 200 z pól formularza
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

/// Pozycja tekstu (odtwarzanie plus przesunięcie, getLyricProgress) i tempo, 0 w pauzie.
fn clock(snap: &na::Snapshot) -> (f64, f64) {
    let offset = ST.with(|s| s.borrow().offset_ms) + global_offset();
    let t = headless::shown_position(snap) + offset as f64 / 1000.0;
    let rate = if !snap.paused && snap.has_source {
        // telewizor gra bez efektów tempa
        if zp::cast_live().is_some() { 1.0 } else { na::playback_rate() }
    } else {
        0.0
    };
    (t, rate)
}

/// Linie dla mini okna: stan tekstu jak `Lyrics.state`, linia bieżąca z podpisami, następna i czasy wypełniania.
#[derive(Default, Clone, PartialEq)]
pub struct MiniLines {
    pub id: String,
    pub state: i32,
    pub idx: Option<usize>,
    pub prev: String,
    pub cur: String,
    pub next: String,
    // zwykły tekst bez czasów (stan 2)
    pub plain: String,
    pub roman: String,
    pub trans: String,
    pub timing: crate::karaoke::Timing,
}

pub fn mini_lines() -> (MiniLines, f64, f64) {
    let (t, rate) = clock(&headless::shown_snapshot());
    let lines = ST.with(|s| {
        let s = s.borrow();
        let idx = (s.state == 1).then(|| active_index(&s.times, t)).flatten();
        let line = |i: usize| s.lines.get(i).map(|v| v.text.clone()).unwrap_or_default();
        let at = |i: Option<usize>| i.and_then(|i| s.extra(Extra::Roman, i));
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
            timing: idx.and_then(|i| s.timing.get(i).cloned()).unwrap_or_default(),
        }
    });
    (lines, t, rate)
}

/// Aktywny wiersz z pozycji; zegar budzi okno dokładnie na wejście następnego.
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
    #[cfg(windows)]
    with_rail(w, |r, _| {
        r.set_clock(t, rate)?;
        if changed {
            r.set_active(idx)?;
        }
        Ok(())
    });
    #[cfg(not(windows))]
    let _ = (changed, idx, rate);
    crate::mini::lyrics_tick();
    crate::overlay::lyrics_tick();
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

/// Rail::new i rysowanie wierszy obracają pętlą zdarzeń (okno Slinta poza ekranem), więc wywołane w tym czasie
/// zmiany szyny nie wchodzą w środek, tylko budują ją od nowa po zakończeniu bieżącej.
#[cfg(windows)]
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

#[cfg(windows)]
fn rebuild(w: &AppWindow) {
    guarded(w, || build(w));
}

/// Zmiana żywej szyny poza pożyczką ST; potem wiersz pod myszą i pasek przewijania nadążają za treścią.
#[cfg(windows)]
fn with_rail(
    w: &AppWindow,
    f: impl FnOnce(&mut crate::lyrics::Rail, f32) -> windows::core::Result<()>,
) {
    let k = w.window().scale_factor();
    guarded(w, || {
        let Some(mut r) = ST.with(|s| s.borrow_mut().rail.take()) else {
            return;
        };
        let hover = ST.with(|s| s.borrow().hover_y).map(|y| y * k);
        if let Err(e) = f(&mut r, k).and_then(|_| r.hover(hover)) {
            zp::diag::warn(format!("[native] szyna tekstu: {e}"));
        }
        ST.with(|s| s.borrow_mut().rail = Some(r));
    });
    thumb(w);
}

/// Szyna powstaje od nowa przy zmianie prostokąta, rozmiaru tekstu albo wierszy; bez tekstu z czasami jej nie ma.
#[cfg(windows)]
fn build(w: &AppWindow) {
    let (area, state, asking) = ST.with(|s| {
        let s = s.borrow();
        (s.area, s.state, s.asking)
    });
    // odpięcie starej szyny wchodzi razem z nową w jej pierwszym commit, bez pustej klatki pomiędzy
    let old = ST.with(|s| s.borrow_mut().rail.take());
    w.global::<Lyrics>().set_thumb_h(0.0);
    if area[2] <= 0.0 || area[3] <= 0.0 || state != 1 || asking {
        if old.is_some() {
            drop(old);
            crate::layers::windows::existing().map(|c| c.commit());
        }
        return;
    }
    drop(old);
    let Some(h) = crate::chrome::hwnd_of(w) else {
        return;
    };
    let comp = match crate::layers::windows::shared(h) {
        Ok(c) => c,
        Err(e) => return zp::diag::warn(format!("[native] kompozytor: {e}")),
    };
    let k = w.window().scale_factor();
    let vw = w.window().size().to_logical(k).width;
    let theme = w.global::<Theme>();
    let rgb = |c: slint::Color| [c.red(), c.green(), c.blue()];
    let unit = |c: slint::Color| {
        [
            c.red() as f32 / 255.0,
            c.green() as f32 / 255.0,
            c.blue() as f32 / 255.0,
        ]
    };
    let accent = unit(theme.get_accent_2());
    let style = crate::lyrics::Style {
        // --font-size z SyncedLyricsRail.css razy --lyrics-scale
        font: font(vw, 0.0215, 18.0, 26.0),
        boost: theme.get_text_boost(),
        text: rgb(theme.get_text_strong()),
        ink: unit(theme.get_ink()),
        glow: [accent[0], accent[1], accent[2], 0.28],
        shade: theme.get_shade(),
        karaoke: prefs::value("zenith_light_lyrics").as_deref() != Some("1"),
        glows: theme.get_skin() != "pixel",
        dim: (theme.get_skin() == "contrast").then_some(0.75),
    };
    // 6 px z prawej zajmuje pasek przewijania listy
    let width = (area[2] - 6.0).max(1.0) * k;
    let rect = [
        crate::layers::flip_x(w.window(), area[0] * k, width),
        area[1] * k,
        width,
        area[3] * k,
    ];
    let (lines, timing, idx) = ST.with(|s| {
        let s = s.borrow();
        (s.verses(), s.timing.clone(), s.idx)
    });
    let (t, rate) = clock(&headless::shown_snapshot());
    let rail = crate::lyrics::Rail::new(comp, h, rect, k, style).and_then(|mut r| {
        r.set_lines(lines)?;
        r.set_timing(timing);
        r.set_clock(t, rate)?;
        r.set_active(idx)?;
        Ok(r)
    });
    match rail {
        Ok(r) => ST.with(|s| s.borrow_mut().rail = Some(r)),
        Err(e) => {
            crate::layers::windows::existing().map(|c| c.commit());
            zp::diag::warn(format!("[native] szyna tekstu: {e}"));
        }
    }
    thumb(w);
}

/// Pasek przewijania listy (6 px, ink .18): scrollTop skacze od razu na cel, treść dojeżdża w kompozytorze.
#[cfg(windows)]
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

// shortcut: poza Windows szyny na warstwach jeszcze nie ma, wiersze pokaże wersja w Slincie (etap 1, macOS i Linux)
#[cfg(not(windows))]
fn rebuild(_: &AppWindow) {}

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
}
