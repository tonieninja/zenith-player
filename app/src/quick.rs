// Małe okno przy zegarze i szukanie skrótem z każdego programu: jedno okno, które znika po utracie fokusu.
use crate::aside::Screen;
use crate::covers::{self, Size};
use crate::ui::{AppWindow, Now, Playing, QuickRow, QuickWindow, Theme};
use i_slint_backend_winit::WinitWindowAccessor;
use serde_json::Value;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};
use zenith_player_lib::native_audio::headless;
use zenith_player_lib::{self as zp, cover_cache, innertube};

/// Ustawienie „Małe okno przy zegarze”; bez niego ikona otwiera całego Zenitha.
pub const PANEL: &str = "zenith_tray_panel";
/// Akcja skrótu globalnego.
pub const ACTION: &str = "quick-search";

// ostatni widoczny wiersz jest ucięty w połowie, więc widać, że lista jedzie dalej
const PANEL_SIZE: (f32, f32) = (360.0, 580.0);
const SEARCH_W: f32 = 560.0;
// pole 44 px z odstępami 12 px, pod nim wiersze jak `row-h` w quick.slint
const SEARCH_H: f32 = 68.0;
const ROW: f32 = 52.0;
const COVER: f32 = 76.0;
const HITS: usize = 20;
const HITS_SEARCH: usize = 7;
// sto najbliższych utworów, cała kolejka jest w dużym oknie; więcej wymaga wierszy tylko wokół widoku
const NEXT: usize = 100;
const DELAY: Duration = Duration::from_millis(120);
// klik w ikonę najpierw zabiera fokus oknu, a dopiero potem zgłasza kliknięcie
const REOPEN: Duration = Duration::from_millis(300);
const DOUBLE: Duration = Duration::from_millis(500);

#[derive(Default)]
struct St {
    gen: u64,
    hits: Vec<Value>,
    thumbs: HashMap<String, Image>,
    // utwór i numer zmiany kolejki, z których są „Następne”
    next_of: (String, u64),
    next: Vec<Value>,
    first: usize,
    // utwór, którego okładka stoi u góry
    cover: String,
    // przewinięcie i wysokość listy
    view: (f32, f32),
}

thread_local! {
    static WIN: RefCell<Option<QuickWindow>> = const { RefCell::new(None) };
    static MAIN: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    static ST: Box<RefCell<St>> = Box::default();
    static HITS_M: Rc<VecModel<QuickRow>> = Rc::default();
    static NEXT_M: Rc<VecModel<QuickRow>> = Rc::default();
    static CLOSED: Cell<Option<Instant>> = const { Cell::new(None) };
    static CLICKED: Cell<Option<Instant>> = const { Cell::new(None) };
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn with_main(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = MAIN.with(|m| m.borrow().upgrade()) {
        f(&w);
    }
}

fn with_quick(f: impl FnOnce(&QuickWindow)) {
    if let Some(q) = WIN.with(|w| w.borrow().as_ref().map(ComponentHandle::clone_strong)) {
        f(&q);
    }
}

pub fn shown() -> bool {
    WIN.with(|w| w.borrow().is_some())
}

pub fn install(w: &AppWindow) {
    MAIN.with(|m| *m.borrow_mut() = w.as_weak());
}

/// Kliknięcie ikony w zasobniku: pierwsze otwiera albo chowa małe okno, drugie zaraz po nim całego Zenitha.
pub fn tray_click() {
    let double = CLICKED.replace(Some(Instant::now())).is_some_and(|t| t.elapsed() < DOUBLE);
    // na Linuksie i macOS ikona nie podaje miejsca, więc okno nie miałoby gdzie stanąć
    if double || !cfg!(windows) || !crate::plugin_opts::flag(PANEL, true) {
        close();
        return with_main(crate::tray::bring_up);
    }
    let just_closed = CLOSED.get().is_some_and(|t| t.elapsed() < REOPEN);
    if shown() {
        close();
    } else if !just_closed {
        open(false);
    }
}

/// Skrót: otwiera szukanie na środku ekranu, drugi raz je chowa.
pub fn toggle_search() {
    if shown() {
        close();
    } else {
        open(true);
    }
}

fn labels() -> ModelRc<SharedString> {
    let keys = [
        "searchPlaceholder",
        "trayShow",
        "nothingPlaying",
        "favs",
        "seekLabel",
        "previousTrack",
        "pause",
        "play",
        "nextTrack",
        "volume",
        "unmute",
        "mute",
        "upNext",
        "upNextEmpty",
        "shuffle",
        "loop",
        "loopAll",
        "loopOne",
    ];
    let v: Vec<SharedString> = keys.iter().map(|k| tr(k).into()).collect();
    ModelRc::new(VecModel::from(v))
}

pub fn open(only_search: bool) {
    let q = match QuickWindow::new() {
        Ok(q) => q,
        Err(e) => return zp::diag::warn(format!("[app] quick window: {e}")),
    };
    crate::appearance::paint_theme(&q.global::<Theme>(), &crate::appearance::tokens());
    q.set_only_search(only_search);
    q.set_still(zp::prefs::value("zenith_reduce_motion").as_deref() == Some("1"));
    q.set_labels(labels());
    HITS_M.with(|m| m.set_vec(Vec::new()));
    NEXT_M.with(|m| m.set_vec(Vec::new()));
    q.set_hits(HITS_M.with(|m| m.clone()).into());
    q.set_next(NEXT_M.with(|m| m.clone()).into());
    q.on_act(|a| act(&a));
    q.on_seek(|t| {
        headless::api_command(&serde_json::json!({ "cmd": "seek", "value": t as f64 }));
        crate::player::poke();
    });
    q.on_set_volume(|v| crate::player::set_volume(v as f64, true));
    q.on_clock(|t| crate::player::clock(t as f64).into());
    q.on_edited(ask);
    q.on_pick(pick);
    q.on_scrolled(|y, h| {
        ST.with(|s| s.borrow_mut().view = (y, h));
        load();
    });
    q.on_jump(|i| {
        let at = ST.with(|s| s.borrow().first) + i.max(0) as usize;
        headless::jump(at);
        crate::player::poke();
    });
    let mut screens = Vec::new();
    with_main(|w| screens = crate::aside::screens(w.window()));
    let cursor = cursor();
    let size = if only_search { (SEARCH_W, SEARCH_H) } else { panel_size(&screens, cursor) };
    let at = spot(&screens, cursor, size, only_search);
    crate::aside::show(&q, size, at, tune, true);
    WIN.with(|s| *s.borrow_mut() = Some(q));
    restart();
    with_main(refresh);
    crate::player::poke();
}

/// Czysty stan nowego okna; wyższy numer unieważnia odpowiedzi, które szły do poprzedniego.
fn restart() {
    let gen = ST.with(|s| s.borrow().gen + 1);
    ST.with(|s| *s.borrow_mut() = St { gen, ..St::default() });
}

/// Okno po utracie fokusu znika całe, więc między użyciami nie zajmuje pamięci.
pub fn close() {
    if let Some(q) = WIN.with(|w| w.borrow_mut().take()) {
        CLOSED.set(Some(Instant::now()));
        let _ = q.hide();
        ST.with(|s| s.borrow_mut().thumbs.clear());
    }
}

/// Miejsce okna przy kursorze stojącym na ikonie: nad paskiem zadań, a przy pasku u góry pod nim.
fn beside(cursor: (i32, i32), size: (i32, i32), area: crate::mini::Place, gap: i32) -> (i32, i32) {
    let clamp = |v: i32, from: i32, len: i32, own: i32| v.min(from + len - own - gap).max(from + gap);
    let top = cursor.1 < area.y + area.h / 2;
    (
        clamp(cursor.0 - size.0 / 2, area.x, area.w, size.0),
        if top { area.y + gap } else { area.y + area.h - size.1 - gap },
    )
}

/// Ekran z kursorem, a bez niego pierwszy.
fn screen(screens: &[Screen], cursor: Option<(i32, i32)>) -> Option<&Screen> {
    let holds = |s: &&Screen| {
        let p = s.whole;
        cursor.is_some_and(|(x, y)| (p.x..p.x + p.w).contains(&x) && (p.y..p.y + p.h).contains(&y))
    };
    screens.iter().find(holds).or(screens.first())
}

/// Niski albo mocno powiększony ekran skraca listę, a nie ucina okno.
fn panel_size(screens: &[Screen], cursor: Option<(i32, i32)>) -> (f32, f32) {
    let (w, h) = PANEL_SIZE;
    let room = screen(screens, cursor).map(|s| s.work.h as f32 * h / s.px((w, h)).1 as f32 - 24.0);
    (w, room.map_or(h, |r| h.min(r)))
}

/// Miejsce na ekranie z kursorem: małe okno przy ikonie, samo szukanie na środku.
fn spot(screens: &[Screen], cursor: Option<(i32, i32)>, size: (f32, f32), only_search: bool) -> Option<(i32, i32)> {
    let s = screen(screens, cursor)?;
    let (size, area) = (s.px(size), s.work);
    Some(match cursor.filter(|_| !only_search) {
        Some(c) => beside(c, size, area, (12.0 * s.scale) as i32),
        None => (area.x + (area.w - size.0) / 2, area.y + area.h / 5),
    })
}

fn tune(q: &QuickWindow) {
    q.set_shown(true);
    use i_slint_backend_winit::EventResult;
    #[cfg(windows)]
    q.window().with_winit_window(|ww| {
        use winit::platform::windows::{CornerPreference, WindowExtWindows};
        ww.set_undecorated_shadow(true);
        ww.set_corner_preference(CornerPreference::Round);
    });
    // system potrafi zgłosić utratę fokusu, zanim okno go dostanie
    let had = Cell::new(false);
    q.window().on_winit_window_event(move |_, ev| {
        crate::engine::used(ev);
        if let winit::event::WindowEvent::Focused(on) = ev {
            if had.replace(*on) && !on {
                // w obsłudze zdarzenia nie wolno usunąć okna, a system zmienia fokus dopiero po tym zgłoszeniu
                slint::Timer::single_shot(Duration::from_millis(60), || {
                    if !focused() {
                        close();
                    }
                });
            }
        }
        EventResult::Propagate
    });
}

/// Gdy system nie odda oknu pierwszego planu, miga nim i zgłasza to jak utratę fokusu, choć pole nadal go ma.
#[cfg(windows)]
fn focused() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
    let mut own = None;
    with_quick(|q| own = crate::chrome::hwnd(q.window()));
    // SAFETY: bez argumentów, czyta tylko stan tego wątku
    own.is_some_and(|h| h == unsafe { GetFocus() })
}

#[cfg(not(windows))]
fn focused() -> bool {
    false
}

#[cfg(windows)]
fn cursor() -> Option<(i32, i32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut p = POINT::default();
    // SAFETY: wskaźnik na lokalną strukturę żyje przez całe wywołanie
    unsafe { GetCursorPos(&mut p) }.ok().map(|()| (p.x, p.y))
}

#[cfg(not(windows))]
fn cursor() -> Option<(i32, i32)> {
    None
}

fn act(a: &str) {
    match a {
        "toggle-play" | "next" | "prev" | "mute" | "shuffle" | "cycle-loop" => crate::player::on_action(a),
        "like" => crate::favorites::toggle(),
        "open-main" => {
            slint::Timer::single_shot(Duration::ZERO, close);
            with_main(crate::tray::bring_up);
        }
        "close" => slint::Timer::single_shot(Duration::ZERO, close),
        _ => {}
    }
}

/// Stan z paska odtwarzacza, wołany jego zegarem jak w mini.
pub fn refresh(w: &AppWindow) {
    with_quick(|q| {
        if q.get_only_search() {
            return;
        }
        let now = w.global::<Now>();
        q.set_has_track(now.get_has_track());
        q.set_title_text(now.get_title());
        q.set_artist(now.get_artist());
        q.set_can_like(now.get_track_id().len() == 11);
        let id = now.get_track_id().to_string();
        if ST.with(|s| std::mem::replace(&mut s.borrow_mut().cover, id.clone()) != id) {
            q.set_has_cover(false);
            // z paska byłaby w jego rozmiarze, a pomniejszana przez okno traci ostrość
            let url = covers::url(&headless::current_track(), Size::Small);
            fetch(url, COVER, move |img| {
                if ST.with(|s| s.borrow().cover == id) {
                    with_quick(|q| {
                        q.set_cover(img);
                        q.set_has_cover(true);
                    });
                }
            });
        }
        q.set_playing(now.get_playing());
        q.set_shuffle(now.get_shuffle());
        q.set_loop_mode(now.get_loop_mode());
        q.set_duration(now.get_duration());
        q.set_time_text(now.get_time_text());
        q.set_end_text(now.get_end_text());
        let p = now.get_progress();
        if (q.get_progress() * 340.0).round() != (p * 340.0).round() {
            q.set_progress(p);
        }
        q.set_volume(if now.get_muted() { 0.0 } else { now.get_volume() });
        q.set_liked(w.global::<Playing>().get_saved());
        if let Some(c) = crate::appearance::cover_rgb() {
            let lift = |v: u8| (v as f32 + (255.0 - v as f32) * 0.6).round() as u8;
            q.set_cover_1(slint::Color::from_rgb_u8(c[0], c[1], c[2]));
            q.set_cover_2(slint::Color::from_rgb_u8(lift(c[0]), lift(c[1]), lift(c[2])));
        }
        upcoming(now.get_track_id().as_str());
    });
}

fn upcoming(id: &str) {
    let key = (id.to_string(), headless::queue_rev());
    if ST.with(|s| s.borrow().next_of == key) {
        return;
    }
    let (i, next) = headless::upcoming(NEXT);
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.next_of = key;
        s.first = i + 1;
        s.next = next;
    });
    render();
}

fn row(t: &Value, thumbs: &HashMap<String, Image>) -> QuickRow {
    let cover = thumbs.get(&covers::url(t, Size::Small)).filter(|i| i.size().width > 0);
    let artist = t["artist"].as_str().unwrap_or("");
    let label = match t["type"].as_str() {
        None | Some("track") => String::new(),
        _ => crate::suggest::type_label(t),
    };
    let sub: Vec<&str> = [label.as_str(), artist].into_iter().filter(|s| !s.is_empty()).collect();
    QuickRow {
        title: t["title"].as_str().unwrap_or("").into(),
        sub: sub.join(" • ").into(),
        cover: cover.cloned().unwrap_or_default(),
        has_cover: cover.is_some(),
    }
}

/// Przepisuje oba spisy i dociąga brakujące okładki.
fn render() {
    ST.with(|s| {
        let s = s.borrow();
        HITS_M.with(|m| m.set_vec(s.hits.iter().map(|t| row(t, &s.thumbs)).collect::<Vec<_>>()));
        NEXT_M.with(|m| m.set_vec(s.next.iter().map(|t| row(t, &s.thumbs)).collect::<Vec<_>>()));
    });
    load();
}

/// Numery wierszy w widoku, z zapasem na jedno przewinięcie kółkiem.
fn in_view((y, h): (f32, f32), len: usize) -> std::ops::Range<usize> {
    let h = if h > 0.0 { h } else { PANEL_SIZE.1 };
    let from = ((y / ROW).max(0.0) as usize).min(len);
    from..(((y + h) / ROW).max(0.0) as usize + 4).clamp(from, len)
}

fn load() {
    let want: HashSet<String> = ST.with(|s| {
        let s = s.borrow();
        let near = |l: &[Value]| -> Vec<String> {
            l[in_view(s.view, l.len())].iter().map(|t| covers::url(t, Size::Small)).collect()
        };
        let all = near(&s.hits).into_iter().chain(near(&s.next));
        all.filter(|u| !u.is_empty() && !s.thumbs.contains_key(u)).collect()
    });
    for url in want {
        ST.with(|s| s.borrow_mut().thumbs.insert(url.clone(), Image::default()));
        fetch(url.clone(), 40.0, move |img| {
            ST.with(|s| s.borrow_mut().thumbs.insert(url.clone(), img));
            ST.with(|s| {
                let s = s.borrow();
                let put = |m: &VecModel<QuickRow>, list: &[Value]| {
                    for (i, t) in list.iter().enumerate() {
                        if i < m.row_count() && covers::url(t, Size::Small) == url {
                            m.set_row_data(i, row(t, &s.thumbs));
                        }
                    }
                };
                HITS_M.with(|m| put(m, &s.hits));
                NEXT_M.with(|m| put(m, &s.next));
            });
        });
    }
}

/// Okładka już w rozmiarze miejsca, w którym stanie.
fn fetch(url: String, side: f32, done: impl FnOnce(Image) + Send + 'static) {
    let mut px = side as u32;
    with_quick(|q| px = (side * q.window().scale_factor()).round() as u32);
    zp::rt::spawn(async move {
        let Ok(bytes) = cover_cache::get(covers::cache_px(px), url).await else { return };
        let Ok(Some(buf)) = zp::rt::heavy(move || covers::fit(&bytes, px, px, 1.0)).await else {
            return;
        };
        let _ = slint::invoke_from_event_loop(move || done(Image::from_rgb8(buf)));
    });
}

/// Własne utwory przed podpowiedziami YouTube, bez powtórzeń i bez tego, co chowają filtry.
fn merge(own: &[Value], theirs: &[Value], keep: impl Fn(&Value) -> bool) -> Vec<Value> {
    let mut seen = HashSet::new();
    let fresh = |t: &&Value| seen.insert(t["id"].as_str().unwrap_or("").to_string());
    own.iter().chain(theirs).filter(|t| keep(t)).filter(fresh).take(HITS).cloned().collect()
}

fn ask() {
    let mut query = String::new();
    with_quick(|q| query = q.get_query().trim().chars().take(crate::suggest::MAX_LEN).collect());
    let gen = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.gen += 1;
        s.gen
    });
    with_quick(|q| q.set_rev(gen as i32));
    if query.is_empty() {
        return show_hits(gen, Vec::new(), "");
    }
    slint::Timer::single_shot(DELAY, move || {
        if ST.with(|s| s.borrow().gen) != gen {
            return;
        }
        zp::rt::spawn(async move {
            let q = query.clone();
            let own = zp::rt::spawn_blocking(move || zp::db_known(q)).await;
            let own = own.ok().and_then(Result::ok).and_then(|v| serde_json::to_value(v).ok());
            let own: Vec<Value> = own.and_then(|v| v.as_array().cloned()).unwrap_or_default();
            let mine = own.clone();
            let _ = slint::invoke_from_event_loop(move || {
                let keep = zp::filters::Keep::now();
                show_hits(gen, merge(&mine, &[], |t| keep.track(t, None)), "loadingMore");
            });
            let found = innertube::suggestions_native(query).await;
            let failed = found.is_err();
            let theirs = found.ok().and_then(|d| d["items"].as_array().cloned()).unwrap_or_default();
            let _ = slint::invoke_from_event_loop(move || {
                let keep = zp::filters::Keep::now();
                let note = if failed { "searchFailed" } else { "noResults" };
                show_hits(gen, merge(&own, &theirs, |t| keep.track(t, None)), note);
            });
        });
    });
}

fn show_hits(gen: u64, mut hits: Vec<Value>, note: &str) {
    if ST.with(|s| s.borrow().gen) != gen {
        return;
    }
    // okno samego szukania rośnie razem z listą, więc ma jej mniej
    with_quick(|q| hits.truncate(if q.get_only_search() { HITS_SEARCH } else { HITS }));
    let n = hits.len();
    ST.with(|s| s.borrow_mut().hits = hits);
    render();
    with_quick(|q| {
        q.set_note(if note.is_empty() { String::new() } else { tr(note) }.into());
        q.set_active(0);
        if q.get_only_search() {
            let rows = if note.is_empty() { 0 } else { n.max(1) };
            let h = SEARCH_H + if rows > 0 { rows as f32 * ROW + 8.0 } else { 0.0 };
            q.window().set_size(slint::LogicalSize::new(SEARCH_W, h));
        }
    });
}

/// Enter gra, Shift+Enter dokłada utwór do kolejki; wykonawca otwiera swoją stronę w dużym oknie.
fn pick(i: i32, queue: bool) {
    let Some(t) = usize::try_from(i).ok().and_then(|i| ST.with(|s| s.borrow().hits.get(i).cloned())) else {
        return;
    };
    let kind = t["type"].as_str().unwrap_or("track");
    if queue && kind == "track" {
        crate::trackmenu::enqueue(&t, false);
    } else {
        crate::play::item(&t, std::slice::from_ref(&t), "", true);
        if matches!(kind, "artist" | "profile") {
            with_main(crate::tray::bring_up);
        }
    }
    slint::Timer::single_shot(Duration::ZERO, close);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mini::Place;
    use serde_json::json;

    #[test]
    fn the_panel_stays_on_screen_next_to_the_clicked_icon() {
        let area = Place { x: 0, y: 0, w: 1920, h: 1032 };
        assert_eq!(beside((1700, 1060), (360, 432), area, 12), (1520, 588));
        assert_eq!(beside((1900, 1060), (360, 432), area, 12), (1548, 588));
        // pasek zadań u góry ekranu
        assert_eq!(beside((900, 10), (360, 432), Place { y: 48, ..area }, 12), (720, 60));
    }

    #[test]
    fn the_window_opens_on_the_screen_with_the_cursor() {
        let at = |x, scale| Screen {
            whole: Place { x, y: 0, w: 1920, h: 1080 },
            work: Place { x, y: 0, w: 1920, h: 1032 },
            scale,
        };
        let all = [at(0, 1.0), at(1920, 1.5)];
        let c = Some((3700, 1060));
        assert_eq!(spot(&all, c, PANEL_SIZE, false), Some((3840 - 540 - 18, 1032 - 870 - 18)));
        assert_eq!(panel_size(&all, c), PANEL_SIZE);
        let low = [Screen { work: Place { x: 0, y: 0, w: 1366, h: 728 }, ..at(0, 1.5) }];
        assert!((panel_size(&low, None).1 - (728.0 / 1.5 - 24.0)).abs() < 1.0);
        assert_eq!(spot(&all, c, (SEARCH_W, SEARCH_H), true), Some((1920 + 540, 206)));
        assert_eq!(spot(&[], c, PANEL_SIZE, false), None);
    }

    #[test]
    fn opening_again_starts_clean_and_drops_late_answers() {
        let old = ST.with(|s| s.borrow().gen);
        ST.with(|s| s.borrow_mut().first = 3);
        restart();
        restart();
        assert_eq!(ST.with(|s| (s.borrow().gen, s.borrow().first)), (old + 2, 0));
    }

    #[test]
    fn only_rows_near_the_view_ask_for_covers() {
        assert_eq!(in_view((0.0, 270.0), 100), 0..9);
        assert_eq!(in_view((520.0, 270.0), 100), 10..19);
        assert_eq!(in_view((520.0, 270.0), 12), 10..12);
        assert_eq!(in_view((-30.0, 270.0), 3), 0..3);
        assert_eq!(in_view((9000.0, 270.0), 3), 3..3);
    }

    #[test]
    fn own_songs_come_first_and_never_twice() {
        let t = |id: &str| json!({ "id": id });
        let got = merge(&[t("a"), t("b")], &[t("b"), t("c"), t("x")], |t| t["id"] != "x");
        let ids: Vec<_> = got.iter().map(|t| t["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["a", "b", "c"]);
    }
}
