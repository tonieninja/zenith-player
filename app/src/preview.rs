//! Podgląd refrenu: przytrzymany lewy Alt i kursor na utworze grają jego najlepszy fragment.
//! Listy nie wiedzą o podglądzie: utwór pod kursorem podaje ta sama droga co menu prawego przycisku.
use crate::ui::{AppWindow, Tips};
use serde_json::Value;
use slint::platform::{PointerEventButton, WindowEvent as Ev};
use slint::{ComponentHandle, LogicalPosition, Timer, TimerMode};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use winit::event::{ElementState, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};
use zenith_player_lib as zp;

pub const KEY: &str = "zenith_chorus_preview";

/// Rośnie z każdym nowym albo przerwanym podglądem, więc poprzedni wie, że ma zamilknąć.
static RUN: AtomicU64 = AtomicU64::new(0);
static USED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static HELD: Cell<bool> = const { Cell::new(false) };
    static PROBE: Cell<bool> = const { Cell::new(false) };
    static FOUND: RefCell<Option<Value>> = const { RefCell::new(None) };
    static PLAYS: RefCell<String> = const { RefCell::new(String::new()) };
    static WAIT: Timer = Timer::default();
}

/// Prawy klik jest teraz tylko pytaniem o utwór pod kursorem, więc żadne menu się nie otwiera.
pub fn probing() -> bool {
    PROBE.get()
}

pub fn found(t: Value) {
    FOUND.set(Some(t));
}

/// Alt puszczony po podglądzie nie ma już otwierać menu systemowego okna.
pub fn swallow_menu() -> bool {
    USED.swap(false, Ordering::Relaxed)
}

/// Każde zdarzenie okna; niczego nie zatrzymuje, tylko patrzy.
pub fn event(w: &AppWindow, ev: &WindowEvent) {
    match ev {
        WindowEvent::KeyboardInput { event, .. } => {
            let alt = event.physical_key == PhysicalKey::Code(KeyCode::AltLeft);
            let down = event.state == ElementState::Pressed;
            if event.repeat && alt {
                return;
            }
            // Alt z innym klawiszem to skrót (Alt+↑/↓ przestawia kolejkę, Alt+Spacja otwiera menu okna)
            let on = alt && down && crate::plugin_opts::flag(KEY, false);
            if !on {
                return let_go(w);
            }
            USED.store(false, Ordering::Relaxed);
            HELD.set(true);
            later(w);
        }
        WindowEvent::CursorMoved { .. } | WindowEvent::MouseWheel { .. } if HELD.get() => later(w),
        WindowEvent::MouseInput { .. } | WindowEvent::Focused(false) | WindowEvent::CursorLeft { .. } => let_go(w),
        _ => {}
    }
}

fn later(w: &AppWindow) {
    let weak = w.as_weak();
    // krótsze naciśnięcie to menu okna albo początek skrótu
    let hold = Duration::from_millis(crate::plugin_opts::level("chorus-preview:hold") as u64);
    WAIT.with(|t| {
        t.start(TimerMode::SingleShot, hold, move || {
            if let Some(w) = weak.upgrade().filter(|_| HELD.get()) {
                look(&w);
            }
        })
    });
}

fn let_go(w: &AppWindow) {
    if HELD.replace(false) {
        WAIT.with(Timer::stop);
        stop(w);
    }
}

fn stop(w: &AppWindow) {
    if !PLAYS.take().is_empty() {
        RUN.fetch_add(1, Ordering::SeqCst);
        crate::menu::hide_tip(w);
    }
}

/// Utwór pod kursorem: nieruchoma ręka zostawia podgląd w spokoju, a puste miejsce go kończy.
fn look(w: &AppWindow) {
    let id = |t: &Value| t["id"].as_str().unwrap_or("").to_string();
    let t = under_cursor(w).filter(|t| crate::playerview::track_id(&id(t)) && !zp::live::is_id(&id(t)));
    let Some(t) = t.filter(|_| !zp::cast_live().is_some()) else { return stop(w) };
    let id = id(&t);
    if PLAYS.with_borrow(|p| *p == id) {
        return;
    }
    stop(w);
    PLAYS.set(id.clone());
    USED.store(true, Ordering::Relaxed);
    let run = RUN.fetch_add(1, Ordering::SeqCst) + 1;
    let live = move || RUN.load(Ordering::SeqCst) == run;
    let (weak, name) = (w.as_weak(), t["title"].as_str().unwrap_or("").to_string());
    let ready = {
        let weak = weak.clone();
        move || {
            let _ = weak.upgrade_in_event_loop(move |w| {
                if live() {
                    tip(&w, &name);
                }
            });
        }
    };
    let span = crate::plugin_opts::level("chorus-preview:span");
    zp::rt::spawn(async move {
        if let Err(e) = zp::native_audio::chorus_preview(id, span, live, ready).await {
            zp::diag::warn(format!("[app] chorus preview: {e}"));
        }
        // skończony fragment gra od nowa dopiero po zejściu z utworu
        let _ = weak.upgrade_in_event_loop(move |w| {
            if live() {
                crate::menu::hide_tip(&w);
            }
        });
    });
}

fn tip(w: &AppWindow, name: &str) {
    let k = f64::from(w.window().scale_factor());
    let (x, y) = crate::menu::cursor();
    let t = w.global::<Tips>();
    t.set_x((x / k) as f32);
    t.set_top((y / k) as f32 - 6.0);
    t.set_bottom((y / k) as f32 + 22.0);
    t.set_side(false);
    t.set_text(format!("{} · {name}", zp::i18n::current().get("chorusPreview")).into());
    t.set_shown(true);
}

fn under_cursor(w: &AppWindow) -> Option<Value> {
    if crate::menu::any_open() || crate::keys::modal(w) {
        return None;
    }
    let k = f64::from(w.window().scale_factor());
    let (x, y) = crate::menu::cursor();
    let position = LogicalPosition::new((x / k) as f32, (y / k) as f32);
    let button = PointerEventButton::Right;
    FOUND.take();
    PROBE.set(true);
    for ev in [Ev::PointerPressed { position, button }, Ev::PointerReleased { position, button }] {
        let _ = w.window().dispatch_event_with_result(ev);
    }
    PROBE.set(false);
    FOUND.take()
}
