// Okna z menu utworu: twórcy, tagi, początek i koniec, poprawka scrobbla i tagi pliku, wszystkie w warstwie Form.
use crate::sharecard::Out;
use crate::toast::{self, Tone};
use crate::trackmenu::clock;
use crate::ui::{AppWindow, Form, FormField, FormPair, LibChip};
use serde_json::{json, Map, Value};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use zenith_player_lib::native_audio::{self as na, headless};
use zenith_player_lib::{self as zp, prefs};

const TWEAK_MAX_DB: i32 = 12;
const TWEAKS: &str = "zenith_song_tweaks";
const FIXES: &str = "zenith_scrobble_fixes";
// okno ma 420 px, a formularz po 24 px wcięcia z boków
const CHIPS_W: f32 = 420.0 - 48.0;

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Credits,
    Tags,
    Tweak,
    Scrobble,
    FileTags,
    Smart,
    Playlist,
    Folder,
    Share,
    TvCode,
    Range,
    Stations,
}

struct State {
    kind: Kind,
    track: Value,
    fields: Vec<String>,
    tags: Vec<String>,
    known: Vec<String>,
    loaded: bool,
    db: i32,
    // tagi kilku utworów naraz: wszystkie i te tagi, które każdy z nich miał przed zmianą
    many: Vec<Value>,
    common: Vec<String>,
}

thread_local! {
    static ST: RefCell<Option<State>> = const { RefCell::new(None) };
    static GEN: Cell<u64> = const { Cell::new(0) };
}

fn kind() -> Option<Kind> {
    ST.with(|s| s.borrow().as_ref().map(|s| s.kind))
}

fn live(gen: u64) -> bool {
    GEN.get() == gen && kind().is_some()
}

pub(crate) fn field(label: &str, value: String, hint: String, now: bool) -> FormField {
    FormField {
        label: tr(label).into(),
        value: value.into(),
        hint: hint.into(),
        now,
        bad: false,
        select: false,
        area: false,
    }
}

/// Czyści okno po poprzednim i zapamiętuje utwór; zwraca numer, po którym spóźnione odpowiedzi poznają nowe okno.
pub(crate) fn show(w: &AppWindow, kind: Kind, t: &Value, title: String, fields: Vec<FormField>) -> u64 {
    let gen = GEN.get() + 1;
    GEN.set(gen);
    crate::sharecard::close(w);
    let f = w.global::<Form>();
    f.set_title(title.into());
    f.set_width(420.0);
    f.set_cols(1);
    f.set_smart(false);
    f.set_titled(false);
    f.set_pills(ModelRc::default());
    f.set_busy_text(SharedString::new());
    for set in [Form::set_desc, Form::set_status, Form::set_tag_text, Form::set_tag_hint] {
        set(&f, SharedString::new());
    }
    for set in [Form::set_note, Form::set_failed, Form::set_left, Form::set_mid, Form::set_ok, Form::set_range_shown] {
        set(&f, SharedString::new());
    }
    f.set_pairs(ModelRc::default());
    f.set_tags(false);
    f.set_picked(ModelRc::default());
    f.set_known(ModelRc::default());
    f.set_off(false);
    f.set_range_count(0);
    f.set_ok_off(false);
    f.set_busy(false);
    ST.with(|s| {
        *s.borrow_mut() = Some(State {
            kind,
            track: t.clone(),
            fields: Vec::new(),
            tags: Vec::new(),
            known: Vec::new(),
            loaded: false,
            db: 0,
            many: Vec::new(),
            common: Vec::new(),
        })
    });
    set_fields(w, fields);
    gen
}

/// Pola okna od nowa; klawiaturę dostaje pierwsze tekstowe.
pub(crate) fn set_fields(w: &AppWindow, fields: Vec<FormField>) {
    let f = w.global::<Form>();
    ST.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut() {
            s.fields = fields.iter().map(|x| x.value.to_string()).collect();
        }
    });
    f.set_focus(fields.iter().position(|x| !x.select).map_or(-1, |i| i as i32));
    f.set_fields(ModelRc::new(VecModel::from(fields)));
}

pub(crate) fn close(w: &AppWindow) {
    ST.with(|s| *s.borrow_mut() = None);
    w.global::<Form>().set_open(false);
    crate::sharecard::close(w);
}

pub(crate) fn set_field(w: &AppWindow, i: usize, change: impl Fn(&mut FormField)) {
    let m = w.global::<Form>().get_fields();
    if let Some(mut f) = m.row_data(i) {
        change(&mut f);
        m.set_row_data(i, f);
    }
}

pub(crate) fn values() -> Vec<String> {
    ST.with(|s| s.borrow().as_ref().map(|s| s.fields.clone()).unwrap_or_default())
}

fn track() -> Value {
    ST.with(|s| s.borrow().as_ref().map(|s| s.track.clone()).unwrap_or_default())
}

pub fn install(w: &AppWindow) {
    let f = w.global::<Form>();
    let weak = w.as_weak();
    f.on_close(move || {
        let Some(w) = weak.upgrade() else { return };
        if !w.global::<Form>().get_busy() || kind() == Some(Kind::Share) {
            close(&w);
        }
    });
    let weak = w.as_weak();
    // klik obok bywa przypadkowy, więc okno z niezapisanymi tagami zamyka dopiero krzyżyk albo Escape
    f.on_outside(move || {
        let Some(w) = weak.upgrade() else { return };
        let f = w.global::<Form>();
        let changed = ST.with(|s| s.borrow().as_ref().is_some_and(|s| s.tags != s.common));
        if f.get_tag_text().trim().is_empty() && !changed {
            f.invoke_close();
        }
    });
    let weak = w.as_weak();
    // twórca często nie ma strony wykonawcy, a wyniki pokazują i ją, i utwory z jego nazwiskiem
    f.on_name_clicked(move |name| {
        let Some(w) = weak.upgrade() else { return };
        close(&w);
        crate::play::open_page(format!("search:{name}"), None);
    });
    let weak = w.as_weak();
    f.on_edit(move |i, text| {
        let Some(w) = weak.upgrade() else { return text };
        let fixed = edited(kind(), i as usize, &text);
        ST.with(|s| {
            if let Some(f) = s.borrow_mut().as_mut().and_then(|s| s.fields.get_mut(i as usize)) {
                f.clone_from(&fixed);
            }
        });
        match kind() {
            Some(Kind::Tweak) => tweak_check(&w),
            Some(Kind::Playlist) => crate::listdlg::keep(&w),
            Some(Kind::Folder) => crate::listdlg::folder_check(&w),
            Some(Kind::Range) => crate::rhythm::check(&w),
            Some(Kind::Smart) => crate::smart::typed(&w),
            Some(Kind::Share) => crate::sharecard::quote(&w, &fixed),
            _ => {}
        }
        fixed.into()
    });
    let weak = w.as_weak();
    f.on_now(move |i| {
        let Some(w) = weak.upgrade() else { return SharedString::new() };
        let at = clock(headless::shown_position(&headless::shown_snapshot()));
        ST.with(|s| {
            if let Some(f) = s.borrow_mut().as_mut().and_then(|s| s.fields.get_mut(i as usize)) {
                f.clone_from(&at);
            }
        });
        tweak_check(&w);
        at.into()
    });
    let weak = w.as_weak();
    f.on_pill_clicked(move |i| {
        if let Some(w) = weak.upgrade() {
            crate::listdlg::choose(&w, i);
        }
    });
    let weak = w.as_weak();
    f.on_options(move |i, x, y, aw, h| {
        let Some(w) = weak.upgrade() else { return };
        let anchor = [x, y, aw, h];
        match kind() {
            Some(Kind::Smart) => crate::smart::options(&w, i, anchor),
            Some(Kind::Folder) => crate::listdlg::folder_options(&w, anchor),
            _ => {}
        }
    });
    let weak = w.as_weak();
    f.on_range(move |i| {
        let Some(w) = weak.upgrade() else { return };
        let db = i - TWEAK_MAX_DB;
        ST.with(|s| s.borrow_mut().as_mut().map(|s| s.db = db));
        let f = w.global::<Form>();
        f.set_range_index(i);
        f.set_range_shown(db_text(db).into());
    });
    let weak = w.as_weak();
    f.on_unpick(move |i| {
        let Some(w) = weak.upgrade() else { return };
        ST.with(|s| {
            if let Some(s) = s.borrow_mut().as_mut().filter(|s| (i as usize) < s.tags.len()) {
                s.tags.remove(i as usize);
            }
        });
        chips(&w);
    });
    let weak = w.as_weak();
    f.on_pick(move |i| {
        let Some(w) = weak.upgrade() else { return };
        let tag = shown_known().get(i as usize).cloned();
        if let Some(tag) = tag {
            tag_add(&w, &tag);
        }
    });
    let weak = w.as_weak();
    f.on_tag_add(move || {
        let Some(w) = weak.upgrade() else { return };
        let text = w.global::<Form>().get_tag_text().to_string();
        tag_add(&w, &text);
    });
    let weak = w.as_weak();
    f.on_left_clicked(move || {
        let Some(w) = weak.upgrade() else { return };
        match kind() {
            Some(Kind::Tweak) => tweak_save(&w, None),
            Some(Kind::Scrobble) => scrobble_save(&w, &[]),
            Some(Kind::Share) => crate::sharecard::export(&w, Out::Gif),
            _ => close(&w),
        }
    });
    let weak = w.as_weak();
    f.on_mid_clicked(move || {
        if let Some(w) = weak.upgrade() {
            crate::sharecard::export(&w, Out::Png);
        }
    });
    let weak = w.as_weak();
    f.on_card_sized(move |side| {
        if let Some(w) = weak.upgrade() {
            crate::sharecard::sized(&w, side);
        }
    });
    let weak = w.as_weak();
    f.on_submit(move || {
        let Some(w) = weak.upgrade() else { return };
        if w.global::<Form>().get_busy() || w.global::<Form>().get_ok_off() {
            return;
        }
        match kind() {
            Some(Kind::Tags) => tags_save(&w),
            Some(Kind::Tweak) => {
                if let Some(t) = tweak_valid(&values()) {
                    tweak_save(&w, Some(t));
                }
            }
            Some(Kind::Scrobble) => scrobble_save(&w, &values()),
            Some(Kind::FileTags) => file_save(&w),
            Some(Kind::Smart) => crate::smart::save(&w),
            Some(Kind::Playlist) => crate::listdlg::create(&w),
            Some(Kind::Folder) => crate::listdlg::folder_save(&w),
            Some(Kind::Range) => crate::rhythm::submit(&w),
            Some(Kind::Stations) => crate::explore::find_station(&w),
            Some(Kind::Share) => crate::sharecard::export(&w, Out::Copy),
            Some(Kind::TvCode) => crate::cast::pair_code(&w, values().concat()),
            _ => {}
        }
    });
}

/// Tekst pola po poprawce: rok i numer utworu to same cyfry w granicy, reszta do 300 znaków.
fn edited(kind: Option<Kind>, i: usize, text: &str) -> String {
    match (kind, i) {
        (Some(Kind::FileTags), 4) => number(text, 9999),
        (Some(Kind::FileTags), 5) => number(text, 999),
        (Some(Kind::Tweak), _) => text.to_string(),
        (Some(Kind::TvCode), _) => text.chars().filter(char::is_ascii_digit).take(8).collect(),
        (Some(Kind::Smart), i) if crate::smart::YEARS.contains(&i) => number(text, 9999),
        (Some(Kind::Smart), _) => text.chars().take(120).collect(),
        (Some(Kind::Folder), _) => text.chars().take(80).collect(),
        (Some(Kind::Playlist), 0) => text.chars().take(150).collect(),
        (Some(Kind::Playlist), _) => text.chars().take(5000).collect(),
        (Some(Kind::Share), _) => text.chars().take(crate::sharecard::QUOTE_MAX).collect(),
        _ => text.chars().take(300).collect(),
    }
}

fn number(text: &str, max: u32) -> String {
    let digits: String = text.chars().filter(char::is_ascii_digit).take(9).collect();
    match digits.parse::<u32>() {
        Ok(n) if n > 0 => n.min(max).to_string(),
        _ => String::new(),
    }
}

/// Podgląd grającego utworu, własny tekst i trzy wyjścia; `quote` to wiersz piosenki albo nic. Rysuje sharecard.rs.
pub fn share(w: &AppWindow, quote: &str) {
    let t = headless::current_track();
    let quote = edited(Some(Kind::Share), 0, quote);
    show(w, Kind::Share, &t, tr("shareCard"), vec![field("shareCardQuote", quote.clone(), String::new(), false)]);
    let f = w.global::<Form>();
    f.set_width(480.0);
    f.set_card(true);
    f.set_card_alt(format!("{} - {}", s(&t, "artist"), s(&t, "title")).into());
    f.set_left(tr("shareCardGif").into());
    f.set_mid(tr("shareCardPng").into());
    f.set_ok(tr("shareCardCopy").into());
    crate::sharecard::open(w);
    crate::sharecard::quote(w, &quote);
    f.set_open(true);
}

/// Wykonawcy, autorzy, producenci i wytwórnia, jak podaje je YouTube Music.
pub fn credits(w: &AppWindow, t: &Value) {
    let gen = show(w, Kind::Credits, t, tr("ctxCredits"), Vec::new());
    let f = w.global::<Form>();
    f.set_desc(format!("{} • {}", s(t, "title"), s(t, "artist")).into());
    f.set_status(tr("loadingMore").into());
    f.set_open(true);
    let task = zp::rt::spawn(zp::innertube::credits_native(s(t, "id")));
    let weak = w.as_weak();
    let _ = slint::spawn_local(async move {
        let got = task.await;
        let Some(w) = weak.upgrade().filter(|_| live(gen)) else { return };
        let f = w.global::<Form>();
        let pairs: Vec<FormPair> = match &got {
            Ok(Ok(v)) => v
                .as_array()
                .map(|a| a.as_slice())
                .unwrap_or_default()
                .iter()
                .map(|c| FormPair {
                    title: s(c, "title").into(),
                    names: ModelRc::new(VecModel::from(
                        c["names"]
                            .as_array()
                            .map(|n| n.iter().filter_map(Value::as_str).map(SharedString::from).collect::<Vec<_>>())
                            .unwrap_or_default(),
                    )),
                })
                .collect(),
            _ => Vec::new(),
        };
        let status = match (&got, pairs.is_empty()) {
            (Ok(Ok(_)), false) => String::new(),
            (Ok(Ok(_)), true) => tr("creditsEmpty"),
            _ => tr("loadFailed"),
        };
        f.set_status(status.into());
        f.set_pairs(ModelRc::new(VecModel::from(pairs)));
    });
}

/// Tagi, które ma każdy z utworów.
fn common(all: Vec<Vec<String>>) -> Vec<String> {
    let mut all = all.into_iter();
    let first = all.next().unwrap_or_default();
    all.fold(first, |acc, t| acc.into_iter().filter(|x| t.contains(x)).collect())
}

/// Tagi utworu po zapisie: bez wspólnych zdjętych w oknie, z dopisanymi, a jego własne zostają.
fn retag(own: Vec<String>, common: &[String], picked: &[String]) -> Vec<String> {
    let mut out: Vec<String> = own.into_iter().filter(|t| !common.contains(t) || picked.contains(t)).collect();
    let new: Vec<String> = picked.iter().filter(|t| !out.contains(t)).cloned().collect();
    out.extend(new);
    out
}

/// Zapis kasuje stare tagi utworu, więc bez udanego odczytu „Zapisz” zostaje wyłączone.
pub fn tags(w: &AppWindow, tracks: &[Value]) {
    let title = match tracks {
        [] => return,
        [t] => s(t, "title"),
        _ => crate::queue::tracks_label(tracks.len()),
    };
    let gen = show(w, Kind::Tags, &tracks[0], tr("libTagsFor").replace("{title}", &title), Vec::new());
    ST.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut() {
            s.many = tracks.to_vec();
        }
    });
    let f = w.global::<Form>();
    f.set_tags(true);
    f.set_tag_hint(tr("libTagPlaceholder").into());
    f.set_ok(tr("libSave").into());
    f.set_ok_off(true);
    f.set_open(true);
    let ids: Vec<String> = tracks.iter().map(|t| s(t, "id")).collect();
    let task = zp::rt::spawn_blocking(move || {
        let own: Result<Vec<_>, String> = ids.into_iter().map(zp::lib_track_tags).collect();
        (own.map(common), zp::lib_tags())
    });
    let weak = w.as_weak();
    let _ = slint::spawn_local(async move {
        let Ok((saved, known)) = task.await else { return };
        let Some(w) = weak.upgrade().filter(|_| live(gen)) else { return };
        let known: Vec<String> = serde_json::to_value(known.unwrap_or_default())
            .ok()
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .map(|t| s(t, "tag"))
            .collect();
        let ok = saved.is_ok();
        ST.with(|s| {
            if let Some(s) = s.borrow_mut().as_mut() {
                let typed = std::mem::take(&mut s.tags);
                let mut all = saved.as_ref().cloned().unwrap_or_default();
                s.common.clone_from(&all);
                for t in typed {
                    if !all.contains(&t) {
                        all.push(t);
                    }
                }
                s.tags = all;
                s.known = known;
                s.loaded = ok;
            }
        });
        match saved {
            Ok(_) => w.global::<Form>().set_ok_off(false),
            Err(e) => toast::push(&toast::error_text(&e), Tone::Error),
        }
        chips(&w);
    });
}

fn shown_known() -> Vec<String> {
    ST.with(|s| {
        let s = s.borrow();
        let Some(s) = s.as_ref() else { return Vec::new() };
        s.known.iter().filter(|k| !s.tags.contains(k)).take(24).cloned().collect()
    })
}

fn tag_add(w: &AppWindow, raw: &str) {
    let v = raw.trim().to_lowercase();
    ST.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut() {
            if !v.is_empty() && !s.tags.contains(&v) {
                s.tags.push(v);
            }
        }
    });
    w.global::<Form>().set_tag_text(SharedString::new());
    chips(w);
}

/// Zawijane chipy z odstępem 6 px; szerokość z pomiaru napisu jak w pasku biblioteki.
fn lay(w: &AppWindow, tags: &[String], active: bool) -> (Vec<LibChip>, f32) {
    let h = 8.0 + crate::library::lh(12.0) + 2.0;
    w.set_probe_size(12.0);
    w.set_probe_weight(400);
    w.set_probe_spacing(0.0);
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let mut out = Vec::new();
    for tag in tags {
        w.set_probe_text(tag.into());
        let cw = w.get_probe_w() + 20.0 + 2.0 + if active { 16.0 } else { 0.0 };
        if x > 0.0 && x + cw > CHIPS_W {
            x = 0.0;
            y += h + 6.0;
        }
        out.push(LibChip {
            id: tag.into(),
            label: tag.into(),
            count: SharedString::new(),
            active,
            x,
            y,
            w: cw,
        });
        x += cw + 6.0;
    }
    let total = if out.is_empty() { 0.0 } else { y + h };
    (out, total)
}

fn chips(w: &AppWindow) {
    let picked = ST.with(|s| s.borrow().as_ref().map(|s| s.tags.clone()).unwrap_or_default());
    let (p, ph) = lay(w, &picked, true);
    let (k, kh) = lay(w, &shown_known(), false);
    let f = w.global::<Form>();
    f.set_picked(ModelRc::new(VecModel::from(p)));
    f.set_picked_h(ph);
    f.set_known(ModelRc::new(VecModel::from(k)));
    f.set_known_h(kh);
}

/// Niedopisany tag z pola też trafia do zapisu.
fn tags_save(w: &AppWindow) {
    let typed = w.global::<Form>().get_tag_text().to_string();
    let Some((mut tags, common, many)) = ST.with(|s| {
        let s = s.borrow();
        s.as_ref().filter(|s| s.loaded).map(|s| (s.tags.clone(), s.common.clone(), s.many.clone()))
    }) else {
        return;
    };
    if !typed.trim().is_empty() {
        tags.push(typed);
    }
    let rows: Vec<zp::LibTrackIn> = many.iter().map(crate::library::track_in).collect();
    w.global::<Form>().set_busy(true);
    let task = zp::rt::spawn_blocking(move || {
        rows.into_iter().try_for_each(|r| {
            let own = zp::lib_track_tags(r.id.clone())?;
            zp::lib_set_tags(r, retag(own, &common, &tags))
        })
    });
    let weak = w.as_weak();
    let _ = slint::spawn_local(async move {
        let got = task.await.map_err(|e| e.to_string()).and_then(|r| r);
        let Some(w) = weak.upgrade() else { return };
        w.global::<Form>().set_busy(false);
        match got {
            Ok(()) => {
                toast::push(&tr("libTagsSaved"), Tone::Success);
                close(&w);
                crate::library::refresh_shelf();
            }
            Err(e) => toast::push(&toast::error_text(&e), Tone::Error),
        }
    });
}

/// `1:05`, `1:02:05` albo same sekundy; puste pole to None, nieczytelne Err.
fn parse_clock(text: &str) -> Result<Option<f64>, ()> {
    let s = text.trim().replace(',', ".");
    if s.is_empty() {
        return Ok(None);
    }
    let parts: Vec<&str> = s.split(':').collect();
    let digits = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    let (last, head) = parts.split_last().ok_or(())?;
    let last_ok = match last.split_once('.') {
        Some((a, b)) => digits(a) && digits(b),
        None => digits(last),
    };
    if parts.len() > 3 || !last_ok || !head.iter().all(|p| digits(p)) {
        return Err(());
    }
    Ok(Some(parts.iter().fold(0.0, |sum, p| sum * 60.0 + p.parse::<f64>().unwrap_or(0.0))))
}

/// Początek i koniec, gdy pola są poprawne, a koniec wypada ponad sekundę po początku.
fn tweak_valid(fields: &[String]) -> Option<(f64, f64)> {
    let start = parse_clock(fields.first()?).ok()?;
    let end = parse_clock(fields.get(1)?).ok()?;
    match end {
        Some(e) if e <= start.unwrap_or(0.0) + 1.0 => None,
        _ => Some((start.unwrap_or(0.0), end.unwrap_or(0.0))),
    }
}

fn tweak_check(w: &AppWindow) {
    let bad = tweak_valid(&values()).is_none();
    w.global::<Form>().set_ok_off(bad);
    for i in 0..2 {
        set_field(w, i, |f| f.bad = bad);
    }
}

fn db_text(db: i32) -> String {
    format!("{}{db} dB", if db > 0 { "+" } else { "" })
}

fn saved(key: &str) -> Map<String, Value> {
    prefs::value(key)
        .and_then(|v| serde_json::from_str::<Value>(&v).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

/// Od której do której sekundy gra ten utwór i o ile głośniej albo ciszej.
pub fn tweak(w: &AppWindow, t: &Value) {
    let id = s(t, "id");
    let old = saved(TWEAKS).get(&id).cloned().unwrap_or_default();
    let num = |k: &str| old[k].as_f64().unwrap_or(0.0);
    let shown = |v: f64| if v > 0.0 { clock(v) } else { String::new() };
    let now = id == s(&headless::current_track(), "id");
    let length = t["durationSec"].as_f64().unwrap_or(0.0);
    let fields = vec![
        field("tweakFrom", shown(num("from")), "0:00".into(), now),
        field("tweakTo", shown(num("to")), clock(length), now),
    ];
    show(w, Kind::Tweak, t, s(t, "title"), fields);
    let db = (num("db").round() as i32).clamp(-TWEAK_MAX_DB, TWEAK_MAX_DB);
    ST.with(|s| s.borrow_mut().as_mut().map(|s| s.db = db));
    let f = w.global::<Form>();
    f.set_range_label(tr("tweakVolume").into());
    f.set_range_count(TWEAK_MAX_DB * 2 + 1);
    f.set_range_index(db + TWEAK_MAX_DB);
    f.set_range_shown(db_text(db).into());
    f.set_left(tr("hkReset").into());
    f.set_ok(tr("tweakSave").into());
    tweak_check(w);
    f.set_open(true);
}

/// Zera nie są zapisywane, a ustawienie bez żadnej wartości znika; silnik bierze nowe od razu.
fn tweak_save(w: &AppWindow, next: Option<(f64, f64)>) {
    let id = s(&track(), "id");
    let db = ST.with(|s| s.borrow().as_ref().map_or(0, |s| s.db));
    let mut kept = Map::new();
    if let Some((from, to)) = next {
        if from > 0.0 {
            kept.insert("from".into(), json!(from));
        }
        if to > 0.0 {
            kept.insert("to".into(), json!(to));
        }
        if db != 0 {
            kept.insert("db".into(), json!(db));
        }
    }
    let mut all = saved(TWEAKS);
    if kept.is_empty() {
        all.remove(&id);
    } else {
        all.insert(id, Value::Object(kept));
    }
    prefs::put(TWEAKS, &Value::Object(all).to_string());
    na::song_tweaks_reload();
    close(w);
}

/// Pod jaką nazwą utwór trafia do Last.fm i ListenBrainz; podpowiedzi to wersja automatyczna.
pub fn scrobble(w: &AppWindow, t: &Value) {
    let id = s(t, "id");
    let fix = saved(FIXES).get(&id).cloned().unwrap_or_default();
    let fields = vec![
        field("npTitle", s(&fix, "track"), String::new(), false),
        field("typeArtist", s(&fix, "artist"), String::new(), false),
        field("typeAlbum", s(&fix, "album"), String::new(), false),
    ];
    let gen = show(w, Kind::Scrobble, t, s(t, "title"), fields);
    let f = w.global::<Form>();
    f.set_desc(tr("scrobbleFixDesc").into());
    f.set_left(tr("hkReset").into());
    f.set_ok(tr("tweakSave").into());
    f.set_open(true);
    let album = s(t, "album");
    let listen = zp::ScrobbleListen {
        artist: s(t, "artist"),
        track: s(t, "title"),
        album: (!album.is_empty()).then_some(album),
        video_id: Some(id),
        ..Default::default()
    };
    let task = zp::rt::spawn(zp::scrobble_preview(listen));
    let weak = w.as_weak();
    let _ = slint::spawn_local(async move {
        let Ok(auto) = task.await else { return };
        let Some(w) = weak.upgrade().filter(|_| live(gen)) else { return };
        for (i, hint) in [auto.track, auto.artist, auto.album].into_iter().enumerate() {
            set_field(&w, i, |f| f.hint = hint.as_str().into());
        }
    });
}

/// Puste pole zostaje automatyczne, a poprawka bez żadnego pola znika.
fn scrobble_save(w: &AppWindow, fields: &[String]) {
    let id = s(&track(), "id");
    let kept: Map<String, Value> = ["track", "artist", "album"]
        .iter()
        .zip(fields)
        .filter(|(_, v)| !v.trim().is_empty())
        .map(|(k, v)| (k.to_string(), json!(v.trim())))
        .collect();
    let mut all = saved(FIXES);
    if kept.is_empty() {
        all.remove(&id);
    } else {
        all.insert(id, Value::Object(kept));
    }
    prefs::put(FIXES, &Value::Object(all).to_string());
    close(w);
}

const FILE_KEYS: [&str; 6] = ["title", "artist", "album", "genre", "year", "track"];

/// Tagi zapisane w pliku z dysku; oryginał zmienia się dopiero po „Zapisz”.
pub fn file_tags(w: &AppWindow, t: &Value) {
    let labels = ["npTitle", "typeArtist", "typeAlbum", "smartGenre", "fileTagsYear", "fileTagsTrack"];
    let fields = labels.iter().map(|l| field(l, String::new(), String::new(), false)).collect();
    let gen = show(w, Kind::FileTags, t, tr("fileTags"), fields);
    let f = w.global::<Form>();
    f.set_width(480.0);
    f.set_cols(2);
    f.set_note(tr("fileTagsHint").into());
    f.set_left(tr("npCancel").into());
    f.set_ok(tr("saveChanges").into());
    f.set_off(true);
    f.set_ok_off(true);
    f.set_open(true);
    let id = s(t, "id");
    let task = zp::rt::spawn_blocking(move || zp::local_tags(id));
    let weak = w.as_weak();
    let _ = slint::spawn_local(async move {
        let got = task.await.map_err(|e| e.to_string()).and_then(|r| r);
        let Some(w) = weak.upgrade().filter(|_| live(gen)) else { return };
        let f = w.global::<Form>();
        match got.map(|t| serde_json::to_value(t).unwrap_or_default()) {
            Ok(tags) => {
                let vals: Vec<String> = FILE_KEYS
                    .iter()
                    .map(|k| match &tags[*k] {
                        Value::Number(n) => n.to_string(),
                        v => v.as_str().unwrap_or("").to_string(),
                    })
                    .collect();
                for (i, v) in vals.iter().enumerate() {
                    set_field(&w, i, |f| f.value = v.as_str().into());
                }
                ST.with(|s| s.borrow_mut().as_mut().map(|s| s.fields = vals));
                f.set_off(false);
                f.set_ok_off(false);
            }
            Err(e) => f.set_failed(toast::error_text(&e).into()),
        }
    });
}

fn file_save(w: &AppWindow) {
    let v = values();
    let get = |i: usize| v.get(i).cloned().unwrap_or_default();
    let tags = json!({
        "title": get(0),
        "artist": get(1),
        "album": get(2),
        "genre": get(3),
        "year": get(4).parse::<u16>().ok(),
        "track": get(5).parse::<u32>().ok(),
    });
    let Ok(tags) = serde_json::from_value::<zp::FileTags>(tags) else { return };
    let id = s(&track(), "id");
    let f = w.global::<Form>();
    f.set_busy(true);
    f.set_failed(SharedString::new());
    let task = zp::rt::spawn_blocking(move || zp::local_tags_save(id, tags));
    let weak = w.as_weak();
    let _ = slint::spawn_local(async move {
        let got = task.await.map_err(|e| e.to_string()).and_then(|r| r.map(|_| ()));
        let Some(w) = weak.upgrade() else { return };
        let f = w.global::<Form>();
        f.set_busy(false);
        match got {
            Ok(()) => close(&w),
            Err(e) => f.set_failed(format!("{} {}", tr("fileTagsFailed"), toast::error_text(&e)).into()),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_fields_and_numbers_parse_like_the_web_dialogs() {
        assert_eq!(parse_clock(""), Ok(None));
        assert_eq!(parse_clock(" 1:05 "), Ok(Some(65.0)));
        assert_eq!(parse_clock("1:02:05"), Ok(Some(3725.0)));
        assert_eq!(parse_clock("7,5"), Ok(Some(7.5)));
        assert!(parse_clock("1:2:3:4").is_err() && parse_clock("1.5:00").is_err() && parse_clock("abc").is_err());
        let f = |a: &str, b: &str| tweak_valid(&[a.to_string(), b.to_string()]);
        assert_eq!(f("", ""), Some((0.0, 0.0)));
        assert_eq!(f("0:10", "0:11"), None);
        assert_eq!(f("0:10", "0:12"), Some((10.0, 12.0)));
        assert_eq!(f("x", ""), None);
        assert_eq!(number("20a24", 9999), "2024");
        assert_eq!(number("123456", 999), "999");
        assert_eq!(number("0", 999), "");
    }

    #[test]
    fn tags_of_many_songs_keep_what_only_one_of_them_has() {
        let v = |s: &str| s.chars().map(String::from).collect::<Vec<_>>();
        let both = common(vec![v("abc"), v("cab"), v("xba")]);
        assert_eq!(both, v("ab"));
        // zdjęte „a”, dopisane „n”
        assert_eq!(retag(v("abc"), &both, &v("bn")), v("bcn"));
        assert_eq!(retag(v("xba"), &both, &v("bn")), v("xbn"));
    }
}
