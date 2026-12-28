//! Powiadomienia: najwyżej cztery, bez powtórek, czas życia z długości tekstu.
use crate::ui::{AppWindow, ToastRow, Toasts};
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone {
    Info,
    Error,
    Success,
}

type Act = Rc<dyn Fn(&AppWindow)>;

struct Item {
    id: i32,
    text: String,
    tone: Tone,
    action: Option<(String, Act)>,
    // koniec odliczania; None, gdy wskaźnik jest nad toastem i zostało `left`
    until: Option<Instant>,
    left: Duration,
}

thread_local! {
    static ITEMS: RefCell<Vec<Item>> = const { RefCell::new(Vec::new()) };
    static SEQ: Cell<i32> = const { Cell::new(1) };
    static TIMER: Timer = Timer::default();
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::new(slint::Weak::default());
    static ROWS: Rc<VecModel<ToastRow>> = Rc::new(VecModel::default());
    static LIVE: (Timer, Cell<i32>) = (Timer::default(), Cell::new(0));
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|x| *x.borrow_mut() = w.as_weak());
    let g = w.global::<Toasts>();
    g.set_items(ROWS.with(|m| ModelRc::from(m.clone())));
    g.on_dismiss(dismiss);
    g.on_act(|id| {
        let act = ITEMS.with(|i| {
            let i = i.borrow();
            i.iter()
                .find(|t| t.id == id)
                .and_then(|t| t.action.as_ref().map(|a| a.1.clone()))
        });
        dismiss(id);
        if let (Some(act), Some(w)) = (act, WINDOW.with(|x| x.borrow().upgrade())) {
            act(&w);
        }
    });
    g.on_hold(hold);
    #[cfg(windows)]
    {
        g.on_host(layers::host);
        g.on_item(layers::item);
    }
}

/// Ok. 70 ms na znak; błędy i toasty z akcją co najmniej 6 s.
fn lifetime(text: &str, tone: Tone, ms: u64, action: bool) -> Duration {
    let floor = if tone == Tone::Error || action {
        6000
    } else {
        0
    };
    Duration::from_millis(ms.max(text.encode_utf16().count() as u64 * 70).max(floor))
}

pub fn push(text: &str, tone: Tone) {
    push_with(text, tone, 3200, None);
}

pub fn push_for(text: &str, tone: Tone, ms: u64) {
    push_with(text, tone, ms, None);
}

/// Toast z przyciskiem `label`; klik zamyka toast i woła `act`.
pub fn push_action(
    text: &str,
    tone: Tone,
    ms: u64,
    label: &str,
    act: impl Fn(&AppWindow) + 'static,
) {
    push_with(text, tone, ms, Some((label.to_string(), Rc::new(act))));
}

/// Dymek z „Cofnij”; `run` rusza dopiero, gdy zniknie nietknięty, więc zamknięcie programu wcześniej niczego nie usuwa.
pub fn undoable(text: &str, undo: impl Fn() + 'static, run: impl FnOnce() + 'static) {
    let left = Rc::new(Cell::new(true));
    let still = left.clone();
    let label = zenith_player_lib::i18n::current().get("undo").to_string();
    let act: Act = Rc::new(move |_| {
        left.set(false);
        undo();
    });
    after(push_with(text, Tone::Success, 6000, Some((label, act))), still, run);
}

// wskaźnik nad dymkiem trzyma go dłużej niż 6 s, więc liczy się dymek, a nie sam czas
fn after(id: i32, still: Rc<Cell<bool>>, run: impl FnOnce() + 'static) {
    Timer::single_shot(Duration::from_secs(1), move || {
        if ITEMS.with_borrow(|i| i.iter().any(|t| t.id == id)) {
            after(id, still, run);
        } else if still.get() {
            run();
        }
    });
}

/// Dymek z odliczaniem: co sekundę bierze treść z `next`, a None go zamyka. Naraz jest jeden taki.
pub fn live(text: &str, tone: Tone, action: Option<(String, Act)>, next: impl Fn() -> Option<String> + 'static) {
    dismiss(LIVE.with(|l| l.1.get()));
    let id = push_with(text, tone, 24 * 3_600_000, action);
    LIVE.with(|l| {
        l.1.set(id);
        l.0.start(TimerMode::Repeated, Duration::from_secs(1), move || {
            if !next().is_some_and(|text| retext(id, text)) {
                LIVE.with(|l| l.0.stop());
                dismiss(id);
            }
        });
    });
}

fn retext(id: i32, text: String) -> bool {
    let at = ITEMS.with(|i| {
        let mut i = i.borrow_mut();
        let at = i.iter().position(|t| t.id == id)?;
        i[at].text = text.clone();
        Some(at)
    });
    // dymek czekający na koniec przejścia nie ma jeszcze wiersza
    if let Some((at, mut row)) = ROWS.with(|m| m.iter().enumerate().find(|(_, r)| r.id == id)) {
        row.text = text.into();
        ROWS.with(|m| m.set_row_data(at, row));
    }
    at.is_some()
}

fn push_with(text: &str, tone: Tone, ms: u64, action: Option<(String, Act)>) -> i32 {
    let same = |t: &Item| t.text == text && t.tone == tone;
    let dup = ITEMS.with(|i| i.borrow().iter().any(same));
    if text.is_empty() || dup && action.is_none() {
        return 0;
    }
    // „Cofnij” z poprzedniego takiego samego dymka cofałoby już nie to, co ostatnie
    ITEMS.with(|i| i.borrow_mut().retain(|t| !same(t)));
    let id = SEQ.replace(SEQ.get() + 1);
    let life = lifetime(text, tone, ms, action.is_some());
    ITEMS.with(|i| {
        let mut i = i.borrow_mut();
        i.push(Item {
            id,
            text: text.to_string(),
            tone,
            action,
            until: Some(Instant::now() + life),
            left: life,
        });
        let over = i.len().saturating_sub(4);
        i.drain(..over);
    });
    // toast wciągnięty w zdjęcie jadącej strony jechałby razem z nią
    if crate::veil::running() {
        slint::Timer::single_shot(Duration::from_secs_f64(crate::veil::time::SLIDE), publish);
    } else {
        publish();
    }
    id
}

fn dismiss(id: i32) {
    let had = ITEMS.with(|i| {
        let mut i = i.borrow_mut();
        let n = i.len();
        i.retain(|t| t.id != id);
        n != i.len()
    });
    if had {
        publish();
    }
}

// najechanie zatrzymuje odliczanie; po zjechaniu zostaje co najmniej 1,5 s
fn hold(id: i32, on: bool) {
    let now = Instant::now();
    ITEMS.with(|i| {
        if let Some(t) = i.borrow_mut().iter_mut().find(|t| t.id == id) {
            match (on, t.until) {
                (true, Some(u)) => (t.left, t.until) = (u.saturating_duration_since(now), None),
                (false, None) => t.until = Some(now + t.left.max(Duration::from_millis(1500))),
                _ => {}
            }
        }
    });
    arm();
}

/// Jeden zegar na najbliższy koniec; wygasłe toasty znikają.
fn arm() {
    let now = Instant::now();
    let (gone, next) = ITEMS.with(|i| {
        let mut i = i.borrow_mut();
        let n = i.len();
        i.retain(|t| t.until.is_none_or(|u| u > now));
        (n != i.len(), i.iter().filter_map(|t| t.until).min())
    });
    if gone {
        return publish();
    }
    TIMER.with(|t| match next {
        Some(u) => t.start(TimerMode::SingleShot, u - now, arm),
        None => t.stop(),
    });
}

fn publish() {
    let rows: Vec<ToastRow> = ITEMS.with(|i| {
        i.borrow()
            .iter()
            .map(|t| ToastRow {
                id: t.id,
                text: t.text.as_str().into(),
                tone: t.tone as i32,
                action: t.action.as_ref().map(|a| a.0.as_str()).unwrap_or("").into(),
            })
            .collect()
    });
    #[cfg(windows)]
    if let Some(w) = WINDOW.with(|x| x.borrow().upgrade()) {
        w.global::<Toasts>()
            .set_layered(crate::layers::windows::existing().is_some());
    }
    #[cfg(windows)]
    layers::keep(&rows.iter().map(|r| r.id).collect::<Vec<_>>());
    let fresh = ROWS.with(|m| fit(m, rows));
    #[cfg(windows)]
    layers::enter(&fresh);
    #[cfg(not(windows))]
    let _ = fresh;
    arm();
}

/// Zmienia tylko to, co przyszło i odeszło: cały model od nowa odtworzyłby też stojące toasty. Oddaje nowe id.
fn fit(m: &VecModel<ToastRow>, rows: Vec<ToastRow>) -> Vec<i32> {
    for at in (0..m.row_count()).rev() {
        if m.row_data(at).is_some_and(|old| rows.iter().all(|r| r.id != old.id)) {
            m.remove(at);
        }
    }
    // nowe dochodzą zawsze na koniec
    let fresh = rows.split_at(m.row_count().min(rows.len())).1.to_vec();
    m.extend(fresh.iter().cloned());
    fresh.iter().map(|r| r.id).collect()
}

/// Po klatce, która zmieniła piksele pod toastami.
pub fn frame() {
    #[cfg(windows)]
    layers::frame();
}

/// Kopie toastów w kompozytorze nad szyną tekstu, z cieniem jak box-shadow: 0 10px 30px .35·shade.
#[cfg(windows)]
mod layers {
    use super::WINDOW;
    use crate::layers::motion::{Ease, Step};
    use crate::layers::windows::{existing, Node};
    use crate::menu::{round_corners, shadow_px};
    use crate::ui::{Theme, Toasts};
    use crate::veil::time;
    use slint::ComponentHandle;
    use std::cell::RefCell;
    use std::collections::HashMap;

    const ID: u32 = 2;
    const SHADOW_Y: f32 = 10.0;
    const SIGMA: f32 = 15.0;

    struct Copy {
        group: Node,
        body: Option<Node>,
        shadow: Option<Node>,
        // prostokąt kopii w px okna; inny rozmiar rysuje cień od nowa
        at: [usize; 4],
    }

    #[derive(Default)]
    struct St {
        host: (f32, f32, f32),
        // y w stosie i wysokość każdego toastu, px logiczne
        items: HashMap<i32, (f32, f32)>,
        order: Vec<i32>,
        copies: HashMap<i32, Copy>,
        mirror: Option<[usize; 4]>,
    }

    thread_local! {
        static ST: RefCell<St> = RefCell::new(St::default());
    }

    pub fn host(x: f32, y: f32, w: f32) {
        ST.with(|s| s.borrow_mut().host = (x, y, w));
        sync();
    }

    pub fn item(id: i32, y: f32, h: f32) {
        ST.with(|s| s.borrow_mut().items.insert(id, (y, h)));
        sync();
    }

    /// Lista toastów po zmianie; zniknięte gasną: kopia w kompozytorze sama, a rysowany w oknie jako stare piksele.
    pub fn keep(ids: &[i32]) {
        let (gone, areas) = ST.with(|s| {
            let mut s = s.borrow_mut();
            let (x, y, wd) = s.host;
            let areas: Vec<[f32; 4]> =
                s.items.extract_if(|id, _| !ids.contains(id)).map(|(_, (iy, h))| [x, y + iy, wd, h]).collect();
            let gone: Vec<Copy> = s.copies.extract_if(|id, _| !ids.contains(id)).map(|(_, c)| c).collect();
            s.order = ids.to_vec();
            (gone, areas)
        });
        if gone.is_empty() {
            if let Some(w) = WINDOW.with(|x| x.borrow().upgrade()) {
                areas.into_iter().for_each(|a| crate::veil::pop(&w, a, SIGMA * 3.0, false));
            }
        } else {
            leave(gone);
        }
        sync();
    }

    /// Nowe toasty: rysowany w oknie wchodzi przenikaniem, a pod kopią zostają stare piksele, aż skończy wchodzić.
    pub fn enter(fresh: &[i32]) {
        let Some(w) = WINDOW.with(|x| x.borrow().upgrade()).filter(|_| !fresh.is_empty()) else { return };
        if !crate::veil::allowed(&w) {
            return;
        }
        // miejsce toastu znamy dopiero po ułożeniu stosu, a zdjęcie musi powstać przed klatką
        crate::settings::lay_out(&w);
        let areas: Vec<[f32; 4]> = ST.with(|s| {
            let s = s.borrow();
            let (x, y, wd) = s.host;
            fresh.iter().filter_map(|id| s.items.get(id)).map(|(iy, h)| [x, y + iy, wd, *h]).collect()
        });
        let copied = w.global::<Toasts>().get_layered();
        for a in areas {
            match copied {
                true => crate::veil::start(&w, a, crate::veil::Kind::Hold),
                false => crate::veil::pop(&w, a, SIGMA * 3.0, false),
            }
        }
    }

    fn leave(gone: Vec<Copy>) {
        let Some(comp) = existing() else { return };
        let step = Step { at: 0.0, secs: time::FADE, from: 1.0, to: 0.0, ease: Ease::Linear };
        let fade = |c: &Copy| comp.motion(&[step]).and_then(|a| c.group.fade(&a));
        let _ = gone.iter().try_for_each(fade).and_then(|_| comp.commit());
        slint::Timer::single_shot(std::time::Duration::from_secs_f64(time::FADE + 0.02), move || {
            drop(gone);
            let _ = comp.commit();
        });
    }

    fn layered() -> Option<slint::Weak<crate::ui::AppWindow>> {
        let w = WINDOW.with(|x| x.borrow().clone());
        let up = w.upgrade()?;
        up.global::<Toasts>().get_layered().then_some(w)
    }

    /// Kopiowany prostokąt okna: cały stos; zmiana wymusza pełną klatkę, więc kopie dostaną świeże piksele.
    fn sync() {
        let Some(w) = layered().and_then(|w| w.upgrade()) else {
            return clear();
        };
        let Some(owner) = crate::chrome::hwnd_of(&w) else {
            return;
        };
        let k = w.window().scale_factor();
        let rect = ST.with(|s| {
            let s = s.borrow();
            let (x, y, wd) = s.host;
            let bottom = s
                .order
                .iter()
                .filter_map(|id| s.items.get(id))
                .map(|(iy, h)| iy + h)
                .fold(0.0, f32::max);
            let px = |v: f32| (v * k).round().max(0.0) as usize;
            (!s.order.is_empty() && bottom > 0.0)
                .then(|| crate::layers::flip_rect(w.window(), [px(x), px(y), px(x + wd), px(y + bottom)]))
        });
        let Some(rect) = rect else {
            return clear();
        };
        if ST.with(|s| s.borrow().mirror) != Some(rect) {
            ST.with(|s| s.borrow_mut().mirror = Some(rect));
            i_slint_backend_winit::mirror(ID, owner.0 as isize, Some(rect));
            w.window().request_redraw();
        }
    }

    fn clear() {
        let had = ST.with(|s| {
            let mut s = s.borrow_mut();
            s.copies.clear();
            s.mirror.take().is_some()
        });
        if !had {
            return;
        }
        if let Some(w) = WINDOW.with(|x| x.borrow().upgrade()) {
            if let Some(h) = crate::chrome::hwnd_of(&w) {
                i_slint_backend_winit::mirror(ID, h.0 as isize, None);
            }
        }
        if let Some(c) = existing() {
            let _ = c.commit();
        }
    }

    pub fn frame() {
        let Some((px, rw, rh)) = i_slint_backend_winit::mirror_take(ID) else {
            return;
        };
        let (Some(comp), Some(w)) = (existing(), WINDOW.with(|x| x.borrow().upgrade())) else {
            return;
        };
        let Some(owner) = crate::chrome::hwnd_of(&w) else {
            return;
        };
        let k = w.window().scale_factor();
        let theme = w.global::<Theme>();
        let (radius, shade) = (12.0 * theme.get_round() * k, theme.get_shade());
        let res = ST.with(|s| -> windows::core::Result<()> {
            let mut s = s.borrow_mut();
            let Some([mx, my, _, _]) = s.mirror else {
                return Ok(());
            };
            let order = s.order.clone();
            for id in order {
                let Some(&(iy, ih)) = s.items.get(&id) else {
                    continue;
                };
                let y0 = (((s.host.1 + iy) * k).round() as usize)
                    .saturating_sub(my)
                    .min(rh);
                let y1 = (((s.host.1 + iy + ih) * k).round() as usize)
                    .saturating_sub(my)
                    .min(rh);
                let (bw, bh) = (rw, y1 - y0);
                if bh == 0 || bw == 0 {
                    continue;
                }
                let mut body: Vec<u32> = (y0..y1)
                    .flat_map(|y| px[y * rw..(y + 1) * rw].iter().copied())
                    .collect();
                round_corners(&mut body, bw, bh, radius);
                let at = [mx, my + y0, bw, bh];
                let fresh = !s.copies.contains_key(&id);
                if fresh {
                    // nowy toast nad starszymi, jak kolejność w DOM
                    let group = comp.overlay()?;
                    s.copies.insert(
                        id,
                        Copy {
                            group,
                            body: None,
                            shadow: None,
                            at: [0; 4],
                        },
                    );
                }
                let c = s.copies.get_mut(&id).expect("wstawiona wyżej");
                if c.at[2..] == at[2..] {
                    if let Some(b) = &c.body {
                        b.update(&body, bw as i32, bh as i32)?;
                    }
                } else {
                    c.body = None;
                    c.shadow = None;
                }
                if c.body.is_none() {
                    // każda nowa warstwa grupy ląduje pod poprzednimi, więc cień powstaje po toaście
                    c.body =
                        Some(comp.layer(owner, Some(&c.group), &body, bw as i32, bh as i32)?);
                    let (spx, pad) = shadow_px(bw, bh, radius, SIGMA * k, 0.35 * shade);
                    let sh = comp.layer(
                        owner,
                        Some(&c.group),
                        &spx,
                        (bw + 2 * pad) as i32,
                        (bh + 2 * pad) as i32,
                    )?;
                    sh.place(
                        at[0] as f32 - pad as f32,
                        at[1] as f32 - pad as f32 + SHADOW_Y * k,
                    )?;
                    c.shadow = Some(sh);
                    if fresh && crate::veil::allowed(&w) {
                        let ride = |from: f32, to: f32| {
                            let ease = Ease::Css(0.16, 1.0, 0.3, 1.0);
                            comp.motion(&[Step { at: 0.0, secs: time::POP, from, to, ease }])
                        };
                        c.group.fade(&ride(0.0, 1.0)?)?;
                        c.group.move_y(&ride((time::POP_SHIFT * k).round(), 0.0)?)?;
                    }
                }
                if c.at != at {
                    c.body
                        .as_ref()
                        .expect("ustawione wyżej")
                        .place(at[0] as f32, at[1] as f32)?;
                    if let Some(sh) = &c.shadow {
                        let pad = (SIGMA * k * 3.0).ceil();
                        sh.place(at[0] as f32 - pad, at[1] as f32 - pad + SHADOW_Y * k)?;
                    }
                    c.at = at;
                }
            }
            Ok(())
        });
        if let Err(e) = res.and_then(|_| comp.commit()) {
            zenith_player_lib::diag::warn(format!("[app] toast over lyrics: {e}"));
        }
    }
}

/// Znany błąd silnika jako zdanie z tłumaczeń, reszta bez zmian.
pub fn error_text(raw: &str) -> String {
    let t = |k: &str| zenith_player_lib::i18n::current().get(k).to_string();
    let l = raw.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|x| l.contains(x));
    let http = l
        .split("http ")
        .skip(1)
        .find_map(|r| r.get(..3).filter(|c| c.bytes().all(|b| b.is_ascii_digit())));
    if has(&["already downloading"]) {
        t("errAlreadyDownloading")
    } else if has(&["downloads limit"]) {
        t("errDownloadsLimit")
    } else if has(&["downloads folder unavailable"]) {
        t("errDownloadsFolder")
    } else if has(&["already offline"]) {
        t("errAlreadyOffline")
    } else if has(&["no stream", "empty download"]) {
        t("errNoStream")
    } else if has(&["cancelled"]) {
        t("errCancelled")
    } else if has(&["not a zenith backup"]) {
        t("errNotBackup")
    } else if has(&["backup from a newer zenith"]) {
        t("errNewerBackup")
    } else if has(&["backup too big"]) {
        t("errBackupTooBig")
    } else if has(&["not connected"]) {
        t("errNotConnected")
    } else if l.trim() == "session expired" {
        t("sessionExpired")
    } else if l.contains("port ") && has(&["10048", "in use", "busy"]) {
        t("errPortBusy")
    } else if let Some((_, left)) = l.split_once("retry in ") {
        let left = left.split(' ').next().and_then(|n| n.parse().ok());
        t("errRateLimited").replace("{time}", &crate::trackmenu::clock(left.unwrap_or(0.0)))
    } else if let Some(code) = http {
        t("errHttp").replace("{code}", code)
    } else if has(&["timed out", "timeout", "time out"]) {
        t("errTimeout")
    } else if has(&["error sending request", "dns", "connection refused", "network", "offline", "response body", "cut short"]) {
        t("errNetwork")
    } else {
        raw.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standing_toasts_keep_their_rows() {
        let rows = |ids: &[i32]| ids.iter().map(|&id| ToastRow { id, ..Default::default() }).collect::<Vec<_>>();
        let m = VecModel::default();
        let now = |ids: &[i32]| {
            let fresh = fit(&m, rows(ids));
            assert_eq!(m.iter().map(|r| r.id).collect::<Vec<_>>(), ids);
            fresh
        };
        assert_eq!(now(&[1, 2]), [1, 2]);
        assert_eq!(now(&[2, 3]), [3]);
        assert!(now(&[3]).is_empty());
        assert!(now(&[]).is_empty());
    }

    #[test]
    fn lifetime_like_the_web() {
        assert_eq!(
            lifetime("ok", Tone::Info, 3200, false),
            Duration::from_millis(3200)
        );
        assert_eq!(
            lifetime("ok", Tone::Error, 3200, false),
            Duration::from_millis(6000)
        );
        assert_eq!(
            lifetime("ok", Tone::Success, 3200, true),
            Duration::from_millis(6000)
        );
        let long = "x".repeat(100);
        assert_eq!(
            lifetime(&long, Tone::Info, 3200, false),
            Duration::from_millis(7000)
        );
    }

    #[test]
    fn a_pause_after_429_says_how_long_it_lasts() {
        assert!(error_text("HTTP 429, retry in 75 s").contains("1:15"));
        assert!(error_text("HTTP 429").contains("429"));
    }
}
