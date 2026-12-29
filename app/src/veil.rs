// Kompozytor porusza stare i nowe piksele okna jako warstwy: pełna klatka 1080p w procesorze trwa za długo.
// tylko Windows bez szkła za oknem; gdzie indziej zostają animacje Slinta, dopóki nie ma tam warstw
use crate::ui::{AppWindow, Pages, Settings, Theme};
use slint::ComponentHandle;

/// Jeden zestaw czasów (s) i przesunięć (px logiczne) dla całego okna.
pub mod time {
    /// zmiana strony, okno dialogowe, szuflada kolejki
    pub const FADE: f64 = 0.16;
    /// dojazd nowej treści; krycie kończy się wcześniej
    pub const SLIDE: f64 = 0.28;
    /// zmiana utworu: okładka i barwy przelewają się, zamiast mrugnąć
    pub const MELT: f64 = 0.5;
    /// zamykane menu
    pub const MENU: f64 = 0.09;
    /// menu, dymek i panel efektów wchodzące nad oknem
    pub const POP: f64 = 0.16;
    /// chowana szuflada kolejki
    pub const LEAVE: f64 = 0.2;
    /// stary dział Ustawień gaśnie do tła; nowy rusza w połowie, więc dwa teksty się nie nakładają
    pub const CLEAR: f64 = 0.1;
    pub const PAGE_SHIFT: f32 = 20.0;
    /// menu i panel efektów dojeżdżają od swojego przycisku
    pub const POP_SHIFT: f32 = 8.0;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Stare piksele gasną nad nowymi.
    Fade,
    /// To samo, wolniej.
    Melt,
    /// Nowe wjeżdżają nad stare z przesunięcia (x, y); z `fade` jeszcze się rozjaśniają.
    Slide { from: (f32, f32), fade: bool },
    /// Stare gasną do samego tła, a nowe wjeżdżają nad nie z przesunięcia w pionie; patrz `swap`.
    Swap(f32),
    /// Jak `Slide` w poziomie, ale jedzie też nad tym, co leży przed prostokątem i czeka na odsłonięcie.
    Push(f32),
    /// Stare leżą bez zmian: nad nimi wchodzi kopia menu albo dymka, a okno pod spodem ma już oryginał.
    Hold,
    /// Szuflada o szerokości prostokąta wjeżdża z prawej nad ciemniejącą stronę.
    DrawerIn,
    /// Stare piksele szuflady wyjeżdżają w prawo, a strona pod nimi jaśnieje.
    DrawerOut,
}

/// Skąd wjeżdża strona `to` otwarta ze strony `from`: odtwarzacz z dołu, reszta z boku zgodnego z kierunkiem.
fn page_kind(from: &str, to: &str, back: bool) -> Kind {
    // rząd zakładek Biblioteki stoi w miejscu, więc podwajałby się w przesuwanej treści
    if from != to && [from, to].into_iter().all(crate::shell::is_library) {
        return Kind::Fade;
    }
    let dir = if back { -1.0 } else { 1.0 };
    let shift = match (from, to) {
        ("player", _) => (0.0, -time::PAGE_SHIFT),
        (_, "player") => (0.0, time::PAGE_SHIFT),
        _ => (dir * time::PAGE_SHIFT, 0.0),
    };
    Kind::Slide { from: shift, fade: true }
}

/// Skórka pixel i „Ogranicz ruch” nie mają ruchu; ustawienie Windows się nie liczy, decyduje przełącznik programu.
pub fn moves(w: &AppWindow) -> bool {
    use i_slint_core::{window::WindowInner, MotionPreference};
    let t = w.global::<Theme>();
    let less = crate::sound::flag("zenith_reduce_motion", false);
    let on = t.get_skin() != "pixel" && !less;
    WindowInner::from_pub(w.window()).context().set_motion_preference(match less {
        true => MotionPreference::Reduced,
        false => MotionPreference::NoPreference,
    });
    t.set_still(!on);
    #[cfg(windows)]
    crate::layers::windows::set_still(!on);
    on
}

/// Szkło za oknem prześwitywałoby przez obie warstwy przejścia.
pub fn allowed(w: &AppWindow) -> bool {
    moves(w)
        && cfg!(windows)
        && w.global::<Theme>().get_glass() == 0.0
        && w.window().is_visible()
        && !w.window().is_minimized()
}

/// Przejście prostokąta okna (x, y, szerokość, wysokość w px logicznych); wołane przed klatką z nowym stanem.
pub fn start(w: &AppWindow, area: [f32; 4], kind: Kind) {
    begin(w, area, kind);
}

/// Jak `start`, ale `f` rusza klatkę później, pod gotową zasłoną: bez tego nowa treść błyskała nad starą.
pub fn under(w: &AppWindow, area: [f32; 4], kind: Kind, f: impl FnOnce(&AppWindow) + 'static) {
    let on = crate::engine::visible() && begin(w, area, kind);
    #[cfg(windows)]
    if let Some(h) = crate::chrome::hwnd_of(w).filter(|_| on) {
        let w = w.as_weak();
        return i_slint_backend_winit::after_frame(h.0 as isize, move || {
            if let Some(w) = w.upgrade() {
                f(&w);
            }
        });
    }
    let _ = on;
    f(w)
}

/// Jak `start`; false, gdy przejścia nie będzie i ruch zostaje animacjom Slinta.
fn begin(w: &AppWindow, area: [f32; 4], kind: Kind) -> bool {
    #[cfg(windows)]
    let on = allowed(w)
        && layers::start(w, area, kind).unwrap_or_else(|e| {
            zenith_player_lib::diag::warn(format!("[app] transition: {e}"));
            false
        });
    #[cfg(not(windows))]
    let on = {
        let _ = (area, kind);
        allowed(w)
    };
    w.global::<Theme>().set_veils(on);
    on
}

/// Niebo, słoje, chmury i kratka stoją za treścią, więc na scenie przesunięcie ruszałoby razem z nią tło.
pub fn settled(w: &AppWindow, kind: Kind) -> Kind {
    if !w.global::<Theme>().get_scenic() {
        return kind;
    }
    match kind {
        Kind::Slide { .. } | Kind::Push(_) => Kind::Fade,
        Kind::Swap(_) => Kind::Swap(0.0),
        k => k,
    }
}

/// Przejście między stronami; `from` i `to` to wpisy historii.
pub fn page(w: &AppWindow, from: &str, to: &str, back: bool) {
    let size = w.window().size().to_logical(w.window().scale_factor());
    // „Kino” zabiera całe okno z paskami, więc jedzie wszystko naraz
    let stage = crate::playerview::layout() == crate::playerview::CINEMA && (from == "player") != (to == "player");
    let area = match stage {
        true => [0.0, 0.0, size.width, size.height],
        false => page_area(w),
    };
    enter(w, area, settled(w, page_kind(from, to, back)));
}

/// Kolumna strony: bez paska bocznego, przypiętej kolejki i odtwarzacza.
pub fn page_area(w: &AppWindow) -> [f32; 4] {
    let size = w.window().size().to_logical(w.window().scale_factor());
    let (x, y) = (w.get_sidebar_w(), w.global::<Theme>().get_titlebar_h());
    [x, y, size.width - x - w.get_dock_w(), size.height - y - w.get_player_h()]
}

fn enter(w: &AppWindow, area: [f32; 4], kind: Kind) {
    let on = begin(w, area, kind);
    // tylko pierwsza klatka: treść wczytana później wchodzi już własną animacją
    w.global::<Theme>().set_entering(on);
    if !on {
        let p = w.global::<Pages>();
        p.set_gone(true);
        // odczyt ustala krycie 0, od którego rusza zastępcza animacja Slinta
        w.get_fresh();
        p.set_gone(false);
    }
}

/// Treść otwartej strony podmieniona na miejscu: sortowanie, filtr, koniec wczytywania, „pusto” i błąd.
pub fn view(w: &AppWindow) {
    enter(w, page_area(w), Kind::Fade);
}

/// Pasek boczny zwinięty albo rozwinięty z szerokości `from`: treść przykrywa albo odsłania jego podpisy.
pub fn sidebar(w: &AppWindow, from: f32) {
    let to = w.get_sidebar_w();
    let size = w.window().size().to_logical(w.window().scale_factor());
    let y = w.global::<Theme>().get_titlebar_h();
    let (rest, h) = (size.width - w.get_dock_w(), size.height - y - w.get_player_h());
    // na scenie tło stoi, a wyspa menu Mochi wystaje nad pasek tytułu i obok paska odtwarzacza
    if w.global::<Theme>().get_scenic() {
        return start(w, [0.0, 0.0, rest, size.height], Kind::Fade);
    }
    if w.global::<crate::ui::Nav>().get_tab() == "player" {
        // tekst utworu leży nad oknem i nie pojechałby z resztą
        return start(w, [0.0, y, rest, h], Kind::Fade);
    }
    // podpisy zaczynają się 18 px przed brzegiem zwiniętego paska; przenikane częściowo gubiłyby pierwsze litery
    let icons = if to > from { from - 18.0 } else { to };
    start(w, [0.0, y, icons, h], Kind::Fade);
    start(w, [to, y, rest - to, h], Kind::Push(from - to));
}

/// Prostokąt kolumny strony od `y` do paska odtwarzacza.
fn column(w: &AppWindow, [x, y, wd]: [f32; 3]) -> [f32; 4] {
    let size = w.window().size().to_logical(w.window().scale_factor());
    let y = y.max(w.global::<Theme>().get_titlebar_h());
    [x, y, wd, size.height - y - w.get_player_h()]
}

/// Kolumna strony od `y` w dół jedzie z przesunięcia `dy`.
pub fn below(w: &AppWindow, at: [f32; 3], dy: f32) {
    let area = column(w, at);
    if area[3] > 0.0 && dy != 0.0 {
        start(w, area, settled(w, Kind::Slide { from: (0.0, dy.clamp(-area[3], area[3])), fade: false }));
    }
}

/// Zmiana działu Ustawień: okno rysuje najpierw samo tło, potem nową treść, i obie klatki trafiają do zasłony.
pub fn swap(w: &AppWindow, at: [f32; 3], dy: f32) {
    w.global::<Settings>().set_bare(true);
    if !begin(w, column(w, at), settled(w, Kind::Swap(dy))) {
        let weak = w.as_weak();
        // jedna klatka bez treści, bo od niej rusza zastępcza animacja Slinta
        slint::Timer::single_shot(std::time::Duration::from_millis(16), move || {
            if let Some(w) = weak.upgrade() {
                w.global::<Settings>().set_bare(false);
            }
        });
    }
}

/// Mały panel nad oknem razem z cieniem `pad` dookoła; z `copied` wchodzi nad nim jego kopia w kompozytorze.
pub fn pop(w: &AppWindow, [x, y, wd, h]: [f32; 4], pad: f32, copied: bool) {
    start(w, [x - pad, y - pad, wd + 2.0 * pad, h + 2.0 * pad], Kind::Fade);
    if copied {
        start(w, [x, y, wd, h], Kind::Hold);
    }
}

/// Otwierana i zamykana kolejka: szuflada jedzie wedle `kind`; false, gdy ma to narysować Slint (8 ms na klatkę).
pub fn drawer(w: &AppWindow, kind: Kind) -> bool {
    if !allowed(w) {
        return false;
    }
    let size = w.window().size().to_logical(w.window().scale_factor());
    let (head, bar) = (w.global::<Theme>().get_head_h(), w.get_player_h());
    // szerokość z QueueLayer; ciemnieje też pasek odtwarzacza pod szufladą
    let wide = (size.width * 0.92).min(380.0);
    let left = size.width - wide;
    start(w, [0.0, head, left, size.height - head], Kind::Fade);
    start(w, [left, size.height - bar, wide, bar], Kind::Fade);
    start(w, [left, head, wide, size.height - head - bar], kind);
    true
}

/// Wiersz listy na stronie: (miejsce, id, y w liście).
pub type Row = (i32, slint::SharedString, f32);

/// Po usunięciu albo dołożeniu wierszy reszta listy dojeżdża na miejsce; `top` to przewinięcie liczone od listy.
pub fn rows(w: &AppWindow, top: f32, old: &[Row], new: &[Row]) {
    let Some((y, by)) = shifted(old, new) else { return };
    let size = w.window().size().to_logical(w.window().scale_factor());
    let (x, head) = (w.get_sidebar_w(), w.global::<Theme>().get_titlebar_h());
    let y = (head + y - top).max(head);
    // pasek przewijania przy prawej krawędzi stoi
    let area = [x, y, size.width - x - 12.0, size.height - y - w.get_player_h()];
    // otwarta kolejka leży na tym samym obszarze i pojechałaby razem z listą
    if area[3] > 0.0 && by.abs() < size.height && !w.global::<crate::ui::Queue>().get_open() {
        start(w, area, settled(w, Kind::Slide { from: (0.0, by), fade: false }));
    }
}

/// Pierwszy ruszony wiersz (y) i skąd jedzie; None, gdy zmiana nie jest jednym usuniętym albo dołożonym ciągiem.
fn shifted(old: &[Row], new: &[Row]) -> Option<(f32, f32)> {
    let from = old.first()?.0.max(new.first()?.0);
    let part = |r: &'_ [Row]| r.partition_point(|r| r.0 < from);
    let (a, b) = (&old[part(old)..], &new[part(new)..]);
    let at = a.iter().zip(b).position(|(a, b)| a.1 != b.1)?;
    let (a, b) = (&a[at..], &b[at..]);
    // jeden wspólny wiersz na końcu widoku trafia się też po sortowaniu
    let same = |a: &[Row], b: &[Row]| {
        let n = a.len().min(b.len());
        (n > 1 || n == 1 && a.len() == b.len()) && a.iter().zip(b).all(|(a, b)| a.1 == b.1)
    };
    (1..a.len().max(b.len())).find_map(|d| {
        if a.get(d..).is_some_and(|a| same(a, b)) {
            Some((a[0].2, a[d].2 - b[0].2))
        } else if b.get(d..).is_some_and(|b| same(a, b)) {
            Some((a[0].2, a[0].2 - b[d].2))
        } else {
            None
        }
    })
}

/// Całe okno pod paskiem tytułu, np. przy otwarciu i zamknięciu okna dialogowego.
pub fn all(w: &AppWindow) {
    let size = w.window().size().to_logical(w.window().scale_factor());
    start(w, [0.0, 0.0, size.width, size.height], Kind::Fade);
}

/// Lista spod pola szukania wchodzi i znika jak pozostałe panele.
pub fn install(w: &AppWindow) {
    // po starcie okna, żeby go nie wydłużać
    #[cfg(windows)]
    crate::aside::ready(w, |w| {
        let weak = w.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_secs(1), move || {
            let owner = weak.upgrade().filter(allowed).and_then(|w| crate::chrome::hwnd_of(&w));
            owner.into_iter().for_each(crate::layers::windows::prepare);
        });
    });
    let weak = w.as_weak();
    w.global::<Pages>().on_turned(move || {
        // ta strona sama woła `view`, gdy ma wszystkie widoczne półki
        if let Some(w) = weak.upgrade().filter(|_| !crate::explore::filling()) {
            view(&w);
        }
    });
    let weak = w.as_weak();
    let last = std::cell::Cell::new(None);
    w.global::<crate::ui::Find>().on_placed(move |x, y, wd, h| {
        let Some(w) = weak.upgrade() else { return };
        let now = (h > 0.0).then_some([x, y, wd, h]);
        if let Some(area) = now.xor(last.replace(now)) {
            // nad szyną tekstu stoi jej kopia z suggest.rs
            #[cfg(windows)]
            let copied = now.is_some() && crate::layers::windows::existing().is_some();
            #[cfg(not(windows))]
            let copied = false;
            pop(&w, area, 54.0, copied);
        }
    });
}

/// Trwa już inne przejście: nowe zdjęcie okna położone na nim odsłoniłoby jego koniec za wcześnie.
pub fn running() -> bool {
    #[cfg(windows)]
    return layers::running();
    #[cfg(not(windows))]
    false
}

/// Ekran ma odstęp krótszy niż 8 ms, więc zdjęcie strony i nowa treść nie mieszczą się w jednym.
pub fn quick(w: &AppWindow) -> bool {
    use i_slint_backend_winit::WinitWindowAccessor;
    let rate = w.window().with_winit_window(|w| w.current_monitor()?.refresh_rate_millihertz()).flatten();
    cfg!(windows) && rate.is_some_and(|r| r > 125_000)
}

#[cfg(windows)]
mod layers {
    use super::{time, Kind};
    use crate::layers::motion::{Ease, Step};
    use crate::layers::windows::{for_veil, Compositor, Node};
    use crate::ui::AppWindow;
    use slint::ComponentHandle;
    use std::cell::RefCell;
    use std::time::{Duration, Instant};
    use windows::core::Result;
    use windows::Win32::Foundation::HWND;

    // okno powyżej 6 mln px (4K) zmienia się bez przejścia, bo dwie jego kopie to 66 MB; dzielić na pasy
    const MOST_PX: usize = 6_000_000;
    // #00000073 z QueueLayer
    const DIM: f32 = 0.45;

    struct Veil {
        id: u32,
        owner: HWND,
        rect: [usize; 4],
        group: Node,
        // stare i nowe piksele, żywe do końca przejścia
        nodes: Vec<Node>,
        kind: Kind,
        // okno narysowało już klatkę z nowym stanem
        drawn: bool,
        // treść doszła pod koniec wjazdu i do tej chwili jeszcze się przenika
        until: Instant,
    }

    thread_local! {
        static V: RefCell<(u32, Vec<Veil>)> = const { RefCell::new((0, Vec::new())) };
    }

    pub fn running() -> bool {
        V.with(|v| !v.borrow().1.is_empty())
    }

    fn end(id: u32) {
        // okno schowane zaraz po kliknięciu nie narysuje klatki, na którą ktoś czeka
        i_slint_backend_winit::release_events();
        let gone = V.with(|v| {
            let v = &mut v.borrow_mut().1;
            v.iter().position(|x| x.id == id && x.until <= Instant::now()).map(|i| v.remove(i))
        });
        if let Some(Veil { owner, group, nodes, .. }) = gone {
            drop((nodes, group));
            let _ = for_veil(owner).and_then(|c| c.commit());
        }
    }

    pub fn start(w: &AppWindow, [x, y, wd, ht]: [f32; 4], kind: Kind) -> Result<bool> {
        let Some(owner) = crate::chrome::hwnd_of(w) else { return Ok(false) };
        let k = w.window().scale_factor();
        let size = w.window().size();
        let px = |v: f32, most: u32| (v * k).round().clamp(0.0, most as f32) as usize;
        let rect = [px(x, size.width), px(y, size.height), px(x + wd, size.width), px(y + ht, size.height)];
        let rect @ [x0, y0, x1, y1] = crate::layers::flip_rect(w.window(), rect);
        if x1 <= x0 || y1 <= y0 || (x1 - x0) * (y1 - y0) > MOST_PX {
            return Ok(false);
        }
        let over = match kind {
            Kind::Fade => over(rect),
            _ => None,
        };
        // treść zmieniona w tej samej klatce co strona wchodzi razem z nią,
        // a zmieniona w trakcie wjazdu przenika się w jadącej warstwie
        if let Some((id, drawn, _)) = over.filter(|o| !o.1 || matches!(o.2, Kind::Slide { .. })) {
            entered(w, owner);
            if drawn {
                let weak = w.as_weak();
                i_slint_backend_winit::after_frame(owner.0 as isize, move || {
                    run(id, retake(id));
                    light(&weak, owner);
                });
            }
            return Ok(true);
        }
        let comp = for_veil(owner)?;
        // pod zasłoną, która jeszcze gaśnie, bo położona na niej urwałaby ją w połowie
        let group = if over.is_some() { comp.veil_under()? } else { comp.veil()? };
        let ahead = if let Kind::Push(by) = kind { (by.min(0.0) * k).round() } else { 0.0 };
        let ahead = if i_slint_core::mirrored() { -ahead } else { ahead };
        let from = x0 as f32 + ahead.min(0.0);
        comp.clip(&group, from, y0 as f32, (x1 - x0) as f32 + ahead.abs(), (y1 - y0) as f32)?;
        let old = comp.shot(owner, &group, rect)?;
        old.place(x0 as f32, y0 as f32)?;
        comp.commit()?;
        if matches!(kind, Kind::Slide { .. } | Kind::Push(_) | Kind::Swap(_) | Kind::DrawerIn) {
            comp.grow(rect, if matches!(kind, Kind::Swap(_)) { 2 } else { 1 })?;
        }
        let id = V.with(|v| {
            let v = &mut *v.borrow_mut();
            // pod przerwanym przejściem na tym samym miejscu leży już gotowy obraz
            v.1.retain(|o| o.rect != rect || over.is_some());
            v.0 += 1;
            v.1.push(Veil { id: v.0, owner, rect, group, nodes: vec![old], kind, drawn: false, until: Instant::now() });
            v.0
        });
        let again = w.as_weak();
        let next = w.as_weak();
        entered(w, owner);
        i_slint_backend_winit::after_frame(owner.0 as isize, move || {
            V.with(|v| v.borrow_mut().1.iter_mut().filter(|x| x.id == id).for_each(|x| x.drawn = true));
            match kind {
                Kind::Swap(_) => empty(id, rect, kind, k, again),
                _ => run(id, go(id, rect, kind, k)),
            }
            light(&next, owner);
        });
        // okno schowane w trakcie nie narysuje klatki, a zasłona nie może zostać na zawsze
        let weak = w.as_weak();
        slint::Timer::single_shot(Duration::from_millis(1500), move || {
            end(id);
            if let (Kind::Swap(_), Some(w)) = (kind, weak.upgrade()) {
                let s = w.global::<crate::ui::Settings>();
                s.set_bare(false);
                s.set_half(false);
            }
        });
        Ok(true)
    }

    /// Zdjęcie i to, co doszło w trakcie z innych wątków, nie mieszczą się w 5 ms, więc następna klatka jest lekka.
    fn light(weak: &slint::Weak<AppWindow>, owner: HWND) {
        let Some(w) = weak.upgrade().filter(super::quick) else { return };
        i_slint_backend_winit::hold_events();
        i_slint_backend_winit::after_build(owner.0 as isize, i_slint_backend_winit::release_events);
        // okno schowane przed tą klatką jej nie złoży, a polecenie „pokaż okno” też by czekało
        slint::Timer::single_shot(Duration::from_millis(500), i_slint_backend_winit::release_events);
        w.window().request_redraw();
    }

    /// Trwająca zasłona nad całym `rect`: id, czy okno narysowało już jej klatkę, i rodzaj.
    fn over([x0, y0, x1, y1]: [usize; 4]) -> Option<(u32, bool, Kind)> {
        V.with(|v| {
            let v = &v.borrow().1;
            let holds = |r: [usize; 4]| r[0] <= x0 && r[1] <= y0 && r[2] >= x1 && r[3] >= y1;
            let over = v.iter().rev().filter(|x| holds(x.rect));
            let slides = |k: Kind| k == Kind::Fade || matches!(k, Kind::Slide { .. });
            over.map(|x| (x.id, x.drawn, x.kind)).find(|x| slides(x.2))
        })
    }

    /// Dopóki jedzie zasłona, okładki pod nią stają od razu: ich rozjaśnianie malowało niewidoczną stronę co klatkę.
    fn entered(w: &AppWindow, owner: HWND) {
        thread_local!(static STAY: slint::Timer = slint::Timer::default());
        let weak = w.as_weak();
        i_slint_backend_winit::after_frame(owner.0 as isize, move || {
            STAY.with(|t| t.start(slint::TimerMode::SingleShot, Duration::from_secs_f64(time::SLIDE), move || {
                if let Some(w) = weak.upgrade() {
                    w.global::<crate::ui::Theme>().set_entering(false);
                }
            }));
        });
        w.window().request_redraw();
    }

    /// Nowe zdjęcie okna staje w jadącej warstwie pod poprzednim, a poprzednie gaśnie.
    fn retake(id: u32) -> Result<()> {
        let secs = V.with(|v| -> Result<f64> {
            let v = &mut v.borrow_mut().1;
            let Some(v) = v.iter_mut().find(|x| x.id == id) else { return Ok(0.0) };
            // układ z `go`: stare piksele, zdjęcie nowych, ich warstwa i zdjęcia, które doszły później
            let last = if v.nodes.len() > 3 { v.nodes.len() - 1 } else { 1 };
            let (Some(top), Some(was)) = (v.nodes.get(2), v.nodes.get(last)) else { return Ok(0.0) };
            let comp = for_veil(v.owner)?;
            let new = comp.shot(v.owner, top, v.rect)?;
            new.place(v.rect[0] as f32, v.rect[1] as f32)?;
            let ease = Ease::Css(0.25, 0.1, 0.25, 1.0);
            was.fade(&comp.motion(&[Step { at: 0.0, secs: time::FADE, from: 1.0, to: 0.0, ease }])?)?;
            comp.commit()?;
            v.nodes.push(new);
            v.until = Instant::now() + Duration::from_secs_f64(time::FADE);
            Ok(time::FADE)
        })?;
        slint::Timer::single_shot(Duration::from_secs_f64(secs + 0.02), move || end(id));
        Ok(())
    }

    fn run(id: u32, done: Result<()>) {
        if let Err(e) = done {
            zenith_player_lib::diag::warn(format!("[app] transition: {e}"));
            end(id);
        }
    }

    /// Klatka z samym tłem ląduje pod starymi pikselami, a okno rysuje już nową treść.
    fn empty(id: u32, rect: [usize; 4], kind: Kind, k: f32, weak: slint::Weak<AppWindow>) {
        run(id, V.with(|v| {
            let v = &mut v.borrow_mut().1;
            let Some(v) = v.iter_mut().find(|x| x.id == id) else { return Ok(()) };
            let bare = for_veil(v.owner)?.shot(v.owner, &v.group, rect)?;
            bare.place(rect[0] as f32, rect[1] as f32)?;
            v.nodes.push(bare);
            Ok(())
        }));
        slint::Timer::single_shot(Duration::ZERO, move || {
            let Some(w) = weak.upgrade() else { return };
            let half = super::quick(&w);
            let s = w.global::<crate::ui::Settings>();
            s.set_half(half);
            s.set_bare(false);
            let Some(key) = crate::chrome::hwnd_of(&w).map(|h| h.0 as isize) else { return };
            w.window().request_redraw();
            let last = move || i_slint_backend_winit::after_frame(key, move || run(id, go(id, rect, kind, k)));
            if !half {
                return last();
            }
            i_slint_backend_winit::after_frame(key, move || {
                slint::Timer::single_shot(Duration::ZERO, move || {
                    let Some(w) = weak.upgrade() else { return };
                    w.global::<crate::ui::Settings>().set_half(false);
                    w.window().request_redraw();
                    last();
                });
            });
        });
    }

    /// Czerń na cały prostokąt grupy z kafelka 32 px; brzeg rozmyty powiększeniem wypada za jej przycięciem.
    fn dark(comp: &Compositor, owner: HWND, parent: &Node, [x0, y0, x1, y1]: [usize; 4]) -> Result<Node> {
        const N: usize = 32;
        let mut tile = comp.layer(owner, Some(parent), &[0xff00_0000; N * N], N as i32, N as i32)?;
        let s = (x1 - x0).max(y1 - y0) as f32 / (N - 2) as f32;
        comp.scale_fixed(&mut tile, s)?;
        tile.place(x0 as f32 - s, y0 as f32 - s)?;
        Ok(tile)
    }

    fn go(id: u32, rect: [usize; 4], kind: Kind, k: f32) -> Result<()> {
        let secs = V.with(|v| -> Result<f64> {
            let v = &mut v.borrow_mut().1;
            let Some(v) = v.iter_mut().find(|x| x.id == id) else { return Ok(0.0) };
            let comp = for_veil(v.owner)?;
            let step = |secs: f64, from: f32, to: f32, ease: Ease| {
                comp.motion(&[Step { at: 0.0, secs, from, to, ease }])
            };
            // --ease-standard dla krycia i ease-out-expo dla ruchu, jak wejście kart
            let (soft, out) = (Ease::Css(0.25, 0.1, 0.25, 1.0), Ease::Css(0.16, 1.0, 0.3, 1.0));
            let right = |x: f32| if i_slint_core::mirrored() { -x } else { x };
            let (x0, wide) = (rect[0] as f32, (rect[2] - rect[0]) as f32);
            let secs = match kind {
                Kind::Hold => time::POP,
                Kind::DrawerIn => {
                    let under = comp.group_over(&v.group, &v.nodes[0])?;
                    let shade = dark(&comp, v.owner, &under, rect)?;
                    under.fade(&step(time::FADE, 0.0, DIM, soft)?)?;
                    let top = comp.group_over(&v.group, &under)?;
                    let new = comp.shot(v.owner, &top, rect)?;
                    new.place(x0, rect[1] as f32)?;
                    top.move_x(&step(time::SLIDE, right(wide), 0.0, out)?)?;
                    v.nodes.extend([shade, under, new, top]);
                    time::SLIDE
                }
                Kind::DrawerOut => {
                    // nowa warstwa grupy ląduje pod starymi pikselami
                    let shade = dark(&comp, v.owner, &v.group, rect)?;
                    shade.fade(&step(time::FADE, DIM, 0.0, soft)?)?;
                    v.nodes[0].move_x(&step(time::LEAVE, x0, x0 + right(wide), out)?)?;
                    v.nodes.push(shade);
                    time::LEAVE
                }
                Kind::Fade | Kind::Melt => {
                    let secs = if kind == Kind::Fade { time::FADE } else { time::MELT };
                    v.group.fade(&step(secs, 1.0, 0.0, soft)?)?;
                    secs
                }
                Kind::Swap(dy) => {
                    let Some(bare) = v.nodes.get(1) else { return Ok(0.0) };
                    let top = comp.group_over(&v.group, bare)?;
                    let new = comp.shot(v.owner, &top, rect)?;
                    new.place(x0, rect[1] as f32)?;
                    v.nodes[0].fade(&step(time::CLEAR, 1.0, 0.0, soft)?)?;
                    let (at, dy) = (time::CLEAR / 2.0, (dy * k).round());
                    let late = |secs: f64, from: f32, to: f32, ease: Ease| {
                        let wait = Step { at: 0.0, secs: at, from, to: from, ease: Ease::Linear };
                        comp.motion(&[wait, Step { at, secs, from, to, ease }])
                    };
                    top.fade(&late(time::FADE, 0.0, 1.0, soft)?)?;
                    top.move_y(&late(time::SLIDE, dy, 0.0, out)?)?;
                    v.nodes.extend([new, top]);
                    at + time::SLIDE
                }
                Kind::Slide { .. } | Kind::Push(_) => {
                    let ((dx, dy), fade) = match kind {
                        Kind::Slide { from, fade } => (from, fade),
                        Kind::Push(by) => ((by, 0.0), false),
                        _ => return Ok(0.0),
                    };
                    let top = comp.group_over(&v.group, &v.nodes[0])?;
                    let new = comp.shot(v.owner, &top, rect)?;
                    new.place(x0, rect[1] as f32)?;
                    let dx = right(dx);
                    if dx != 0.0 {
                        top.move_x(&step(time::SLIDE, (dx * k).round(), 0.0, out)?)?;
                    }
                    if dy != 0.0 {
                        top.move_y(&step(time::SLIDE, (dy * k).round(), 0.0, out)?)?;
                    }
                    if fade {
                        top.fade(&step(time::FADE, 0.0, 1.0, soft)?)?;
                    }
                    v.nodes.extend([new, top]);
                    time::SLIDE
                }
            };
            comp.commit()?;
            Ok(secs)
        })?;
        slint::Timer::single_shot(Duration::from_secs_f64(secs + 0.02), move || end(id));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_come_from_the_side_they_are_on() {
        let from = |k: Kind| match k {
            Kind::Slide { from, fade: true } => from,
            k => panic!("{k:?}"),
        };
        assert!(from(page_kind("home", "explore", false)).0 > 0.0);
        assert!(from(page_kind("home", "explore", true)).0 < 0.0);
        assert!(from(page_kind("home", "player", true)).1 > 0.0, "odtwarzacz zawsze z dołu");
        assert!(from(page_kind("player", "home", true)).1 < 0.0);
        assert_eq!(page_kind("library", "library:albums", false), Kind::Fade);
        assert_eq!(page_kind("favorites", "library:collections:lib:3", true), Kind::Fade);
        assert!(from(page_kind("library:albums", "collection:VL1", false)).0 > 0.0);
    }

    #[test]
    fn rows_slide_only_when_one_run_left_or_came() {
        let list = |from: i32, ids: &str| -> Vec<Row> {
            let row = |(k, c): (usize, char)| (from + k as i32, c.to_string().into(), (from + k as i32) as f32 * 58.0);
            ids.chars().enumerate().map(row).collect()
        };
        let by = |a: &str, b: &str| shifted(&list(0, a), &list(0, b));
        assert_eq!(by("abcd", "acde"), Some((58.0, 58.0)), "usunięty b, z dołu dochodzi e");
        assert_eq!(by("abcde", "axybc"), Some((58.0, -116.0)), "dołożone x i y");
        assert_eq!(by("abcd", "axyb"), None, "jeden wspólny wiersz to za mało");
        assert_eq!(by("abc", "ac"), Some((58.0, 58.0)), "krótka lista");
        assert_eq!(by("abcd", "abcd"), None);
        assert_eq!(by("abcd", "dcba"), None, "sortowanie");
        assert_eq!(by("", "abc"), None);
        assert_eq!(shifted(&list(0, "abcdef"), &list(2, "cdefgh")), None, "przewinięcie");
    }
}
