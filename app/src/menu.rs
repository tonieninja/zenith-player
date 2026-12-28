//! Jedno otwarte menu, położenie; nad szyną tekstu pokazuje je kopia okna.
use crate::ui::{AppWindow, Menu, MenuItem};
use i_slint_core::{input::FocusReason, item_tree::ItemWeak, window::WindowInner};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

type OnSelect = Rc<dyn Fn(&AppWindow, &str)>;
type Keep = Rc<dyn Fn(&str) -> bool>;

struct Open {
    id: &'static str,
    // pozycje, po których menu zostaje otwarte
    keep: Keep,
    // przycisk menu w px logicznych: klik w niego przełącza menu, więc nie zamyka go jako klik obok
    anchor: [f32; 4],
    // co miało fokus przed otwarciem
    back: ItemWeak,
    on_select: OnSelect,
    #[cfg(windows)]
    layers: Option<mirror::Layers>,
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::new(slint::Weak::default());
    static CURSOR: Cell<(f64, f64)> = const { Cell::new((-1.0, -1.0)) };
}

/// Lista ma najwyżej 320×300 px, chyba że jej pole jest szersze.
const MAX_W: f32 = 320.0;
const MAX_H: f32 = 300.0;

/// Menu przycisku ma 300 px, wyłącznik mieści swoje 11 pozycji, a menu utworu sięga 720 px nad paskiem odtwarzacza.
fn max_h(w: &AppWindow, id: &str) -> f32 {
    if id != "track" {
        return if id == "sleep" { 380.0 } else { MAX_H };
    }
    let view = w.window().size().to_logical(w.window().scale_factor());
    720f32.min(view.height - w.get_player_h() - 16.0).max(MAX_H)
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|x| *x.borrow_mut() = w.as_weak());
    let m = w.global::<Menu>();
    let weak = w.as_weak();
    m.on_select(move |key| {
        // pusta lista to napis, nie pozycja: ani nie zamyka menu, ani nic nie robi
        let Some(w) = weak.upgrade().filter(|_| !key.is_empty()) else { return };
        let Some((f, keep)) = OPEN.with(|o| o.borrow().as_ref().map(|o| (o.on_select.clone(), (o.keep)(&key)))) else {
            return;
        };
        if !keep {
            close(&w);
        }
        f(&w, &key);
    });
    let weak = w.as_weak();
    m.on_typed(move |t| weak.upgrade().is_some_and(|w| typed(&w, &t)));
    let weak = w.as_weak();
    m.on_close(move || {
        if let Some(w) = weak.upgrade() {
            close(&w);
        }
    });
    use i_slint_backend_winit::{EventResult, WinitWindowAccessor};
    use winit::event::{ElementState, MouseButton, WindowEvent};
    let weak = w.as_weak();
    w.window().on_winit_window_event(move |win, ev| {
        let Some(w) = weak.upgrade() else {
            return EventResult::Propagate;
        };
        crate::engine::used(ev);
        if crate::hotkeys::key(ev) {
            return EventResult::PreventDefault;
        }
        crate::preview::event(&w, ev);
        #[cfg(not(windows))]
        frame(&w, ev);
        #[cfg(target_os = "macos")]
        win.with_winit_window(|win| crate::mac::lights(&w, win));
        match ev {
            WindowEvent::CursorMoved { position, .. } => {
                let x = crate::layers::flip_x(w.window(), position.x as f32, 1.0);
                CURSOR.set((x.into(), position.y));
                crate::cinema::moved(&w, (position.y / f64::from(win.scale_factor())) as f32);
            }
            WindowEvent::CursorLeft { .. } => crate::cinema::left(),
            WindowEvent::KeyboardInput { event, .. } => {
                crate::keys::placed(event.physical_key);
                // puszczenie Taba zgasiłoby dymek właśnie zaznaczonej kontrolki
                if event.state == ElementState::Pressed {
                    hide_tip(&w);
                }
                crate::cinema::wake(&w)
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            } => pressed(&w),
            // palec i pióro nie wysyłają MouseInput ani CursorMoved
            WindowEvent::Touch(t) => {
                let (x, k) = (crate::layers::flip_x(w.window(), t.location.x as f32, 1.0), win.scale_factor());
                if t.phase == winit::event::TouchPhase::Started {
                    CURSOR.set((x.into(), t.location.y));
                    pressed(&w);
                }
                if crate::longpress::touch(&w, t.phase, t.id, (x / k, t.location.y as f32 / k)) {
                    return EventResult::PreventDefault;
                }
            }
            // strona odjeżdżałaby spod dymku i menu, które stoją przy swoim miejscu
            WindowEvent::MouseWheel { .. } => {
                hide_tip(&w);
                if OPEN.with(|o| o.borrow().is_some()) && !inside(panel(&w), at(win)) {
                    close(&w);
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: button @ (MouseButton::Back | MouseButton::Forward),
                ..
            } if !crate::keys::modal(&w) => {
                let to = if *button == MouseButton::Back { "back" } else { "forward" };
                w.global::<crate::ui::Nav>().invoke_go(to.into());
            }
            // zmiana rozmiaru zamyka menu zamiast przesuwać je za przyciskiem; przesuwać, gdy będzie potrzeba
            WindowEvent::Resized(_) => {
                close(&w);
                crate::stretch::moved();
                crate::cinema::resized(&w);
            }
            WindowEvent::Focused(false) => crate::notices::focus_lost(),
            WindowEvent::Focused(true) => {
                crate::notices::focus_back();
                crate::update::back();
                // tapetę zmienia się w innym oknie, więc po powrocie mogła być już inna
                crate::pane::refresh(&w);
            }
            WindowEvent::DroppedFile(path) => crate::dropped::file(path),
            WindowEvent::ThemeChanged(t) => {
                crate::appearance::system_theme(*t == winit::window::Theme::Light)
            }
            _ => {}
        }
        EventResult::Propagate
    });
    #[cfg(windows)]
    i_slint_backend_winit::on_mirror(|| {
        mirror::frame();
        crate::toast::frame();
        crate::cinema::frame();
        crate::nerd::frame();
    });
}

/// Stan okna dla silnika, ikony maksymalizacji i obrazów składanych w Ruście; na Windows podaje go chrome.rs.
#[cfg(not(windows))]
fn frame(w: &AppWindow, ev: &winit::event::WindowEvent) {
    use winit::event::WindowEvent;
    thread_local!(static SCALE: Cell<f32> = const { Cell::new(1.0) });
    let k = w.window().scale_factor();
    if SCALE.replace(k) != k {
        let weak = w.as_weak();
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            if let Some(w) = weak.upgrade() {
                crate::rescale(&w);
            }
        });
    }
    match ev {
        WindowEvent::Focused(on) => crate::engine::set_focused(*on),
        WindowEvent::Occluded(hidden) => crate::engine::set_visible(!hidden && !w.window().is_minimized()),
        WindowEvent::Resized(_) => {
            w.set_is_max(w.window().is_maximized());
            crate::engine::set_visible(w.window().is_visible() && !w.window().is_minimized());
        }
        _ => {}
    }
}

/// Jak mousedown w fazie przechwytywania: klik obok zamyka menu i dalej trafia w swój cel.
fn pressed(w: &AppWindow) {
    hide_tip(w);
    // przy szybkim ruchu i kliknięciu przycisk zauważa kursor dopiero po wciśnięciu i wstawiłby dymek pod otwarte menu
    let weak = w.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(60), move || {
        if let Some(w) = weak.upgrade() {
            hide_tip(&w);
        }
    });
    let heard = [crate::keys::stop_listening(), crate::hotkeys::stop_listening()];
    if heard.contains(&true) {
        crate::settings::refresh();
    }
    let (x, y) = at(w.window());
    let anchor = OPEN.with(|o| o.borrow().as_ref().map(|o| o.anchor));
    if anchor.is_some_and(|a| !inside(a, (x, y)) && !inside(panel(w), (x, y))) {
        close(w);
    }
    crate::suggest::press(w, x, y);
    crate::effects::press(w, x, y);
    crate::cinema::wake(w);
}

/// Wskaźnik w px logicznych.
fn at(win: &slint::Window) -> (f32, f32) {
    let (k, (x, y)) = (f64::from(win.scale_factor()), CURSOR.get());
    ((x / k) as f32, (y / k) as f32)
}

fn inside([l, t, w, h]: [f32; 4], (x, y): (f32, f32)) -> bool {
    x >= l && x < l + w && y >= t && y < t + h
}

/// Wskaźnik w px fizycznych okna, po odbiciu jak w Slincie; (-1, -1) przed pierwszym ruchem.
pub fn cursor() -> (f64, f64) {
    CURSOR.get()
}

pub fn any_open() -> bool {
    OPEN.with(|o| o.borrow().is_some())
}

pub fn is_open(id: &str) -> bool {
    OPEN.with(|o| o.borrow().as_ref().is_some_and(|o| o.id == id))
}

/// Prostokąt listy w px logicznych okna; rozmiar zna dopiero Slint po rozłożeniu pozycji.
fn panel(w: &AppWindow) -> [f32; 4] {
    let m = w.global::<Menu>();
    let (pw, ph) = (w.get_menu_w(), w.get_menu_h());
    let y = if m.get_drop_up() {
        m.get_y() - ph
    } else {
        m.get_y()
    };
    [m.get_x(), y, pw, ph]
}

/// panel-w z menu.slint, policzone sondą tekstu, bo wiersze listy powstają dopiero przy rozmieszczeniu.
fn panel_w(w: &AppWindow, min_w: f32) -> f32 {
    let m = w.global::<Menu>();
    w.set_probe_size(13.0);
    w.set_probe_weight(w.global::<crate::ui::Theme>().get_fw_semi());
    w.set_probe_spacing(0.0);
    let rows = m.get_items().iter().fold(0.0f32, |acc, it| {
        w.set_probe_text(it.label.clone());
        acc.max(20.0 + w.get_probe_w() + if it.mark { 26.0 } else { 0.0 })
    });
    w.set_probe_text(m.get_header());
    let rows = rows.max(20.0 + w.get_probe_w() + if m.get_header_busy() { 22.0 } else { 0.0 });
    (rows + 14.0 + if m.get_scrolls() { 8.0 } else { 0.0 }).clamp(min_w, MAX_W.max(min_w))
}

/// Sekcja pozycji, nad którą stoi sama kreska zamiast nagłówka.
pub const SEP: &str = "-";

/// Po takiej przerwie w pisaniu następna litera zaczyna szukanie od nowa.
const TYPE_GAP: Duration = Duration::from_secs(1);

/// Litery przeskakują do pozycji, która się od nich zaczyna, i nigdy nie odpalają skrótu odtwarzacza.
fn typed(w: &AppWindow, text: &str) -> bool {
    thread_local!(static TYPED: RefCell<(String, Option<Instant>)> = RefCell::default());
    // klawisze specjalne Slint podaje jako znaki prywatne Unicode
    let letter = |c: char| !c.is_control() && !('\u{e000}'..='\u{f8ff}').contains(&c);
    if text.is_empty() || !text.chars().all(letter) {
        return false;
    }
    let key = TYPED.with_borrow_mut(|(all, at)| {
        if at.replace(Instant::now()).is_none_or(|t| t.elapsed() > TYPE_GAP) {
            all.clear();
        }
        if !all.is_empty() || text != " " {
            all.push_str(&text.to_lowercase());
        }
        all.clone()
    });
    if key.is_empty() {
        return false;
    }
    let m = w.global::<Menu>();
    let labels: Vec<String> = m.get_items().iter().map(|r| r.label.to_lowercase()).collect();
    match typed_at(&labels, m.get_cur().max(0) as usize, &key) {
        Some(i) => {
            m.set_cur(i as i32);
            m.set_keys(true);
        }
        // żadna nazwa nie ma tu spacji, więc ma ona wybrać pozycję
        None if text == " " => return false,
        None => {}
    }
    true
}

/// Powtarzana litera idzie do następnej pozycji na nią, a całe słowo szuka od bieżącej.
fn typed_at(labels: &[String], at: usize, key: &str) -> Option<usize> {
    let first = key.chars().next()?;
    let (from, len) = if key.chars().all(|c| c == first) { (1, first.len_utf8()) } else { (0, key.len()) };
    let n = labels.len();
    (from..n + from).map(|d| (at + d) % n).find(|&i| labels[i].starts_with(&key[..len]))
}

/// Wysokość listy bez zawijania podpowiedzi: wiersz 33 px, z podpowiedzią 50, nagłówek sekcji 25 (pierwszy) albo 29.
fn natural_height(items: &[MenuItem]) -> f32 {
    let mut h = 14.0;
    for (i, it) in items.iter().enumerate() {
        if !it.section.is_empty() && (i == 0 || items[i - 1].section != it.section) {
            h += if it.section == SEP {
                9.0
            } else if i == 0 {
                25.0
            } else {
                29.0
            };
        }
        h += if it.hint.is_empty() { 33.0 } else { 50.0 };
    }
    h
}

/// Otwiera menu `id` pod przyciskiem `anchor` (px logiczne okna) albo nad nim, gdy pod spodem brak miejsca.
pub fn open(
    w: &AppWindow,
    id: &'static str,
    anchor: [f32; 4],
    items: Vec<MenuItem>,
    on_select: impl Fn(&AppWindow, &str) + 'static,
) {
    place(w, id, anchor, items, Rc::new(|_: &str| false), Rc::new(on_select));
}

/// Jak `open`, ale wybór pozycji, dla której `keep` zwraca true, nie zamyka menu.
pub fn open_keeping(
    w: &AppWindow,
    id: &'static str,
    anchor: [f32; 4],
    items: Vec<MenuItem>,
    keep: impl Fn(&str) -> bool + 'static,
    on_select: impl Fn(&AppWindow, &str) + 'static,
) {
    place(w, id, anchor, items, Rc::new(keep), Rc::new(on_select));
}

/// Ptaszek przy pozycji `key` otwartego menu; false, gdy już go ma (drugi klik nic nie dodaje).
pub fn mark(w: &AppWindow, key: &str) -> bool {
    let items = w.global::<Menu>().get_items();
    let Some((i, mut it)) = items.iter().enumerate().find(|(_, it)| it.key == key) else { return true };
    if it.mark {
        return false;
    }
    it.mark = true;
    items.set_row_data(i, it);
    true
}

/// Nagłówek otwartego menu `id` (nad pozycjami); znika z zamknięciem menu.
pub fn header(w: &AppWindow, id: &str, text: &str, busy: bool) {
    if is_open(id) {
        let m = w.global::<Menu>();
        m.set_header(text.into());
        m.set_header_busy(busy);
    }
}

/// Nowe pozycje otwartego menu `id`; inna liczba pozycji liczy położenie od nowa.
pub fn update(w: &AppWindow, id: &str, items: Vec<MenuItem>) {
    let Some((id, anchor, keep, f)) = OPEN.with(|o| {
        o.borrow()
            .as_ref()
            .filter(|o| o.id == id)
            .map(|o| (o.id, o.anchor, o.keep.clone(), o.on_select.clone()))
    }) else {
        return;
    };
    let m = w.global::<Menu>();
    if m.get_items().row_count() != items.len() {
        // pozycja wskazana strzałkami zostaje wskazana, choć lista zmieniła długość
        let lit = m.get_items().row_data(m.get_cur().max(0) as usize).filter(|_| m.get_keys());
        let at = lit.and_then(|l| items.iter().position(|i| i.key == l.key));
        place(w, id, anchor, items, keep, f);
        if let Some(at) = at {
            m.set_cur(at as i32);
            m.set_keys(true);
        }
        return;
    }
    m.set_scrolls(natural_height(&items) > m.get_max_h());
    m.set_items(ModelRc::new(VecModel::from(items)));
}

fn place(
    w: &AppWindow,
    id: &'static str,
    anchor: [f32; 4],
    items: Vec<MenuItem>,
    keep: Keep,
    on_select: OnSelect,
) {
    if crate::preview::probing() {
        return;
    }
    close(w);
    let m = w.global::<Menu>();
    m.set_owner(id.into());
    let tall = natural_height(&items);
    let view = w.window().size().to_logical(w.window().scale_factor());
    let est = tall.min(max_h(w, id));
    let bottom = anchor[1] + anchor[3];
    // menu utworu kończy się nad paskiem odtwarzacza, menu przycisków paska nie
    let bar = if id == "track" { w.get_player_h() } else { 0.0 };
    let (below, above) = (view.height - bar - bottom - 14.0, anchor[1] - 14.0);
    // gdy nie mieści się w żadną stronę, idzie tam, gdzie miejsca więcej, i przewija się w nim
    let drop_up = below < est - 6.0 && (above >= est - 6.0 || above > below);
    // menu spod kursora, które nie mieści się w żadnej ze stron, podjeżdża w górę, zamiast się w niej przewijać
    let slide = anchor[3] == 0.0 && below.max(above) < est - 6.0;
    let drop_up = drop_up && !slide;
    let limit = max_h(w, id).min(if slide { est } else if drop_up { above } else { below }).max(72.0);
    m.set_max_h(limit);
    m.set_scrolls(tall > limit);
    // lista wyboru zaczyna od wybranej pozycji, przewinięta tak, żeby było ją widać
    // w menu z „Dodaj do” ptaszek mówi, gdzie utwór już jest, więc od niego nie zaczyna
    let cur = items.iter().position(|i| i.mark && !matches!(id, "track" | "lib-add")).unwrap_or(0);
    m.set_start((natural_height(&items[..cur]) - limit / 2.0).clamp(0.0, (tall - limit).max(0.0)));
    m.set_items(ModelRc::new(VecModel::from(items)));
    let min_w = anchor[2].max(200.0);
    m.set_min_w(min_w);
    m.set_cur(cur as i32);
    m.set_keys(false);
    // długie pozycje (np. nazwy urządzeń) poszerzają menu ponad min_w, więc liczy się jego prawdziwa szerokość
    let own = panel_w(w, min_w);
    // lista w ustawieniach otwiera się przy brzegu karty, więc szersza od przycisku rośnie do jej środka
    let inward = id == "settings" && anchor[0] + anchor[2] / 2.0 > view.width / 2.0;
    let from = if inward { anchor[0] + anchor[2] - own } else { anchor[0] };
    let left = from.min(view.width - own - 8.0).max(8.0);
    let edge = if slide {
        (view.height - bar - 8.0 - est).max(8.0)
    } else if drop_up {
        anchor[1] - 6.0
    } else {
        bottom + 6.0
    };
    m.set_x(left);
    m.set_y(edge);
    m.set_drop_up(drop_up);
    #[cfg(windows)]
    let layers = mirror::show(w, left, edge, drop_up);
    #[cfg(windows)]
    m.set_layered(layers.is_some());
    let back = WindowInner::from_pub(w.window()).focus_item.borrow().clone();
    m.set_open(true);
    m.set_turn(m.get_turn().wrapping_add(1));
    if m.get_layered() {
        // prawdziwy rozmiar listy powstaje z klatką, a pod większą zasłoną nic się nie zmienia
        let top = if drop_up { edge - limit } else { edge };
        crate::veil::start(w, [left, top, MAX_W.max(min_w), limit], crate::veil::Kind::Hold);
    }
    OPEN.with(|o| {
        *o.borrow_mut() = Some(Open {
            id,
            back,
            keep,
            anchor,
            on_select,
            #[cfg(windows)]
            layers,
        })
    });
}

/// Dymek znika po kliknięciu, a zniszczona kontrolka sama go nie schowa.
pub fn hide_tip(w: &AppWindow) {
    let tips = w.global::<crate::ui::Tips>();
    if !tips.get_text().is_empty() {
        tips.set_text("".into());
        tips.set_shown(false);
    }
}

pub fn close(w: &AppWindow) {
    let Some(was) = OPEN.with(|o| o.borrow_mut().take()) else {
        return;
    };
    #[cfg(windows)]
    if let Some(l) = was.layers {
        mirror::hide(l);
    }
    w.global::<Menu>().set_handed(hand_back(w, &was.back));
    w.global::<Menu>().set_open(false);
    w.global::<Menu>().set_header("".into());
}

/// Fokus wraca do `back`; pole szukania rozwinęłoby podpowiedzi, a coś spoza ekranu przewinęłoby stronę.
pub fn hand_back(w: &AppWindow, back: &ItemWeak) -> bool {
    use i_slint_core::items::TextInput;
    let item = back.upgrade().filter(|i| i.is_visible() && i.downcast::<TextInput>().is_none());
    if let Some(item) = &item {
        WindowInner::from_pub(w.window()).set_focus_item(item, true, FocusReason::Programmatic);
    }
    item.is_some()
}

/// Piksele poza zaokrąglonym rogiem (promień `r` w px) gasną, krawędź łuku dostaje częściowe krycie.
pub(crate) fn round_corners(px: &mut [u32], w: usize, h: usize, r: f32) {
    let n = (r.ceil() as usize).min(w / 2).min(h / 2);
    for y in 0..n {
        for x in 0..n {
            let dx = (r - (x as f32 + 0.5)).max(0.0);
            let dy = (r - (y as f32 + 0.5)).max(0.0);
            let cover = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            if cover >= 1.0 {
                continue;
            }
            for (cx, cy) in [
                (x, y),
                (w - 1 - x, y),
                (x, h - 1 - y),
                (w - 1 - x, h - 1 - y),
            ] {
                let p = &mut px[cy * w + cx];
                let ch = |s: u32| ((((*p >> s) & 0xff) as f32 * cover).round() as u32) << s;
                *p = ch(24) | ch(16) | ch(8) | ch(0);
            }
        }
    }
}

/// Czarny cień zaokrąglonego prostokąta w px (premultiplied) z marginesem `pad` wokół; `sigma` w px.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn shadow_px(w: usize, h: usize, r: f32, sigma: f32, alpha: f32) -> (Vec<u32>, usize) {
    let pad = (sigma * 3.0).ceil() as usize;
    let (ow, oh) = (w + 2 * pad, h + 2 * pad);
    let mut shape = vec![0xff00_0000u32; w * h];
    round_corners(&mut shape, w, h, r);
    let mut mask = vec![0.0f32; ow * oh];
    for y in 0..h {
        for x in 0..w {
            mask[(y + pad) * ow + x + pad] = (shape[y * w + x] >> 24) as f32 / 255.0;
        }
    }
    let a = alpha.clamp(0.0, 1.0);
    let px = crate::blur::gauss(&mask, ow, oh, sigma)
        .iter()
        .map(|v| ((v * a * 255.0).round().clamp(0.0, 255.0) as u32) << 24)
        .collect();
    (px, pad)
}

#[cfg(windows)]
mod mirror {
    use super::{panel, round_corners, shadow_px, MAX_W, OPEN, WINDOW};
    use crate::layers::motion::{Ease, Step};
    use crate::layers::windows::{existing, shared, Node};
    use crate::ui::{AppWindow, Theme};
    use crate::veil::time;
    use slint::ComponentHandle;

    const ID: u32 = 1;
    // box-shadow: 0 18px 40px rgb(0 0 0 / .55·shade); rozmycie CSS to dwie sigmy
    const SHADOW_Y: f32 = 18.0;
    const SIGMA: f32 = 20.0;
    // tak rozmyty cień wygląda tak samo powiększony czterokrotnie, a w pełnej rozdzielczości liczył się 6 ms
    const COARSE: f32 = 4.0;

    pub struct Layers {
        owner: windows::Win32::Foundation::HWND,
        group: Node,
        // kopiowany prostokąt okna w px: największa lista, jaka zmieści się przy przycisku
        rect: [usize; 4],
        drop_up: bool,
        // bez zasłony oryginał w oknie widać od razu, a jadąca kopia by go dwoiła
        moves: bool,
        // lista i jej cień; nowy rozmiar listy rysuje cień od nowa
        size: (usize, usize),
        shadow: Option<Node>,
        body: Option<Node>,
    }

    pub fn show(w: &AppWindow, left: f32, edge: f32, drop_up: bool) -> Option<Layers> {
        let owner = crate::chrome::hwnd_of(w)?;
        let comp = shared(owner).ok()?;
        let k = w.window().scale_factor();
        let size = w.window().size();
        let max_h = w.global::<crate::ui::Menu>().get_max_h();
        let x0 = (left * k).round().max(0.0) as usize;
        let max_w = MAX_W.max(w.global::<crate::ui::Menu>().get_min_w());
        let x1 = (((left + max_w) * k).round() as usize).min(size.width as usize);
        let e = (edge * k).round().max(0.0) as usize;
        let (y0, y1) = if drop_up {
            (e.saturating_sub((max_h * k).round() as usize), e)
        } else {
            (
                e,
                (e + (max_h * k).round() as usize).min(size.height as usize),
            )
        };
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let group = comp.overlay().ok()?;
        group.set_opacity(0.0).ok()?;
        let rect = crate::layers::flip_rect(w.window(), [x0, y0, x1, y1]);
        i_slint_backend_winit::mirror(ID, owner.0 as isize, Some(rect));
        w.window().request_redraw();
        Some(Layers {
            owner,
            group,
            rect,
            drop_up,
            moves: crate::veil::allowed(w),
            size: (0, 0),
            shadow: None,
            body: None,
        })
    }

    /// Po klatce, która zmieniła piksele pod menu: kopia samej listy w kompozytorze, za pierwszym razem z przenikaniem.
    pub fn frame() {
        let (Some(comp), Some(w)) = (existing(), WINDOW.with(|x| x.borrow().upgrade())) else {
            return;
        };
        let k = w.window().scale_factor();
        let [_, _, pw, ph] = panel(&w).map(|v| (v * k).round() as usize);
        let theme = w.global::<Theme>();
        let (radius, shade) = (12.0 * theme.get_round() * k, theme.get_shade());
        OPEN.with(|o| {
            let mut o = o.borrow_mut();
            let Some(l) = o.as_mut().and_then(|o| o.layers.as_mut()) else {
                return;
            };
            // podświetlany wiersz zmienia listę w każdej klatce, więc jej piksele idą prosto z lustra
            let mut body = Vec::new();
            let [mut pw, mut ph, mut ox, mut oy] = [pw, ph, 0, 0];
            i_slint_backend_winit::mirror_with(ID, |px, rw, rh| {
                (pw, ph) = (pw.min(rw), ph.min(rh));
                body.reserve_exact(pw * ph);
                // lista otwarta w górę przylega do dolnej krawędzi kopiowanego prostokąta
                oy = if l.drop_up { rh - ph } else { 0 };
                ox = if i_slint_core::mirrored() { rw - pw } else { 0 };
                px.chunks_exact(rw).skip(oy).take(ph).for_each(|row| body.extend_from_slice(&row[ox..ox + pw]));
            });
            if body.is_empty() {
                return;
            }
            round_corners(&mut body, pw, ph, radius);
            let (x, y) = ((l.rect[0] + ox) as f32, (l.rect[1] + oy) as f32);
            let (bw, bh) = (pw as i32, ph as i32);
            let res = (|| {
                if l.size == (pw, ph) {
                    if let Some(b) = &l.body {
                        return b.update(&body, bw, bh);
                    }
                }
                let first = l.body.is_none();
                l.body = None;
                l.shadow = None;
                // każda nowa warstwa grupy ląduje pod poprzednimi, więc cień powstaje po liście
                let b = comp.layer(l.owner, Some(&l.group), &body, bw, bh)?;
                b.place(x, y)?;
                let less = |v: usize| (v as f32 / COARSE).round() as usize;
                let (spx, pad) = shadow_px(less(pw), less(ph), radius / COARSE, SIGMA * k / COARSE, 0.55 * shade);
                let [sw, sh] = [less(pw), less(ph)].map(|v| (v + 2 * pad) as i32);
                let mut s = comp.layer(l.owner, Some(&l.group), &spx, sw, sh)?;
                comp.scale_fixed(&mut s, COARSE)?;
                let pad = pad as f32 * COARSE;
                s.place(x - pad, y - pad + SHADOW_Y * k)?;
                l.shadow = Some(s);
                l.body = Some(b);
                l.size = (pw, ph);
                if first {
                    // przenikanie 0,12 s
                    let fade = comp.motion(&[Step {
                        at: 0.0,
                        secs: 0.12,
                        from: 0.0,
                        to: 1.0,
                        ease: Ease::Css(0.25, 0.1, 0.25, 1.0),
                    }])?;
                    l.group.fade(&fade)?;
                    if l.moves {
                        let from = time::POP_SHIFT * k * if l.drop_up { 1.0 } else { -1.0 };
                        let ease = Ease::Css(0.16, 1.0, 0.3, 1.0);
                        let step = Step { at: 0.0, secs: time::POP, from: from.round(), to: 0.0, ease };
                        l.group.move_y(&comp.motion(&[step])?)?;
                    }
                }
                Ok(())
            })();
            if let Err(e) = res.and_then(|_| comp.commit()) {
                zenith_player_lib::diag::warn(format!("[app] menu over lyrics: {e}"));
            }
        });
    }

    /// Zamykana lista gaśnie jako sama kopia w kompozytorze; w oknie już jej nie ma.
    pub fn hide(l: Layers) {
        i_slint_backend_winit::mirror(ID, l.owner.0 as isize, None);
        let Some(c) = existing() else { return };
        let secs = time::MENU;
        let step = Step { at: 0.0, secs, from: 1.0, to: 0.0, ease: Ease::Linear };
        let _ = c.motion(&[step]).and_then(|a| l.group.fade(&a)).and_then(|_| c.commit());
        slint::Timer::single_shot(std::time::Duration::from_secs_f64(secs + 0.02), move || {
            drop(l);
            let _ = c.commit();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_finds_a_whole_name_and_one_letter_walks() {
        let all = ["automatic", "new caledonia", "new zealand", "nigeria", "norway"].map(String::from);
        let go = |at, key| typed_at(&all, at, key);
        assert_eq!((go(0, "n"), go(1, "nn"), go(4, "n")), (Some(1), Some(2), Some(1)));
        assert_eq!((go(1, "ne"), go(1, "new z"), go(2, "no")), (Some(1), Some(2), Some(4)));
        assert_eq!((go(0, "x"), typed_at(&[], 0, "n")), (None, None));
    }

    #[test]
    fn corners_fade_out_and_the_middle_stays() {
        let (w, h) = (40, 30);
        let mut px = vec![0xff10_2030u32; w * h];
        round_corners(&mut px, w, h, 12.0);
        for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
            assert_eq!(px[y * w + x], 0, "róg {x},{y}");
        }
        assert_eq!(px[15 * w + 20], 0xff10_2030);
        assert_eq!(px[12], 0xff10_2030, "brzeg za łukiem");
        let edge = px[3 * w + 3] >> 24;
        assert!(edge > 0 && edge < 255, "łuk wygładzony: {edge}");
    }

    #[test]
    fn natural_height_matches_the_web_rows() {
        let it = |section: &str, hint: &str| MenuItem {
            key: "k".into(),
            section: section.into(),
            label: "l".into(),
            hint: hint.into(),
            mark: false,
            danger: false,
        };
        // z wzorca: sekcja 25, wiersze 33 i 50, druga sekcja 29, ramka i padding 14
        let items = [it("A", ""), it("A", "h"), it("B", "")];
        assert_eq!(
            natural_height(&items),
            14.0 + 25.0 + 33.0 + 50.0 + 29.0 + 33.0
        );
    }
}
