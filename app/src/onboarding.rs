// Ekran startowy (Onboarding.tsx): powitanie ze zgodą i raportami o awariach (#84), potem kroki konfiguracji.
use crate::ui::{AppWindow, Nav, OnbChoice};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use zenith_player_lib::{self as zp, prefs};

const DONE_KEY: &str = "zenith_onboarding_done";
const LEGAL_KEY: &str = "zenith_legal_ack";
// ONBOARDING_VERSION i LEGAL_ACK_VERSION z utils/onboarding.ts
const VERSION: &str = "1";
const CRASH_KEY: &str = "zenith_crash_reports";
const PRIVACY_URL: &str = "https://zenithplayer.me/privacy/";
// przełączniki, o których warto zdecydować od razu: co widać na Discordzie, co robi zamknięcie okna
const CHOICES: [&str; 4] = ["system-tray", "discord-rpc", "crossfade", "restricted-mode"];

thread_local! {
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

fn legal() -> bool {
    prefs::value(LEGAL_KEY).as_deref() == Some(VERSION)
}

fn done() -> bool {
    prefs::value(DONE_KEY).as_deref() == Some(VERSION)
}

/// Ten sam klucz co w Ustawieniach; „false” zostało po wersji webowej.
pub fn crash_reports_on() -> bool {
    !matches!(prefs::value(CRASH_KEY).as_deref(), Some("0" | "false"))
}

fn steps() -> Vec<&'static str> {
    // gust zapisuje się tylko na koncie
    let mut s = vec!["account"];
    if zp::innertube::signed_in_native() {
        s.push("taste");
    }
    s.extend(["import", "choices"]);
    s
}

fn choices() -> Vec<OnbChoice> {
    let mut out = Vec::new();
    if let Some(r) = crate::settings::row_of("region") {
        out.push(OnbChoice {
            id: "region".into(),
            name: r.name,
            desc: SharedString::new(),
            select: true,
            value: r.value,
            on: false,
        });
    }
    out.extend(CHOICES.iter().filter_map(|id| {
        let r = crate::settings::row_of(id)?;
        (!r.unavailable).then(|| OnbChoice {
            id: (*id).into(),
            name: r.name,
            desc: r.desc,
            on: r.on,
            select: false,
            value: SharedString::new(),
        })
    }));
    out
}

/// Stan z silnika i ustawień do warstwy; wołane po każdej zmianie w Ustawieniach i po zalogowaniu.
pub fn refresh() {
    with_window(|w| {
        let onb = w.global::<crate::ui::Onb>();
        if !onb.get_open() {
            return;
        }
        let steps = steps();
        let index = (onb.get_index().max(0) as usize).min(steps.len() - 1);
        onb.set_index(index as i32);
        onb.set_count(steps.len() as i32);
        onb.set_step(steps[index].into());
        onb.set_signed(zp::innertube::signed_in_native());
        onb.set_crash_on(crash_reports_on());
        onb.set_language(
            crate::settings::row_of("language")
                .map(|r| r.value)
                .unwrap_or_default(),
        );
        if steps[index] == "choices" {
            onb.set_choices(ModelRc::new(VecModel::from(choices())));
        }
    });
}

fn show(phase: i32) {
    with_window(|w| {
        let onb = w.global::<crate::ui::Onb>();
        onb.set_phase(phase);
        onb.set_index(0);
        onb.set_open(true);
    });
    refresh();
}

fn mark() {
    prefs::put(LEGAL_KEY, VERSION);
    prefs::put(DONE_KEY, VERSION);
}

fn finish() {
    mark();
    with_window(|w| {
        let onb = w.global::<crate::ui::Onb>();
        onb.set_open(false);
        onb.set_choices(ModelRc::default());
        w.global::<crate::ui::Keys>().set_home_rev(w.global::<crate::ui::Keys>().get_home_rev() + 1);
    });
}

fn step_by(d: i32) {
    with_window(|w| {
        let onb = w.global::<crate::ui::Onb>();
        onb.set_index((onb.get_index() + d).max(0));
    });
    refresh();
}

fn go(w: &AppWindow, to: &str) {
    finish();
    w.global::<Nav>().invoke_go(to.into());
}

/// „Pokaż wprowadzenie” w Ustawieniach: bez zgody od powitania, z nią od pierwszego kroku.
pub fn replay() {
    prefs::clear(DONE_KEY);
    show(if legal() { 1 } else { 0 });
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|s| *s.borrow_mut() = w.as_weak());
    let onb = w.global::<crate::ui::Onb>();
    onb.on_finish(finish);
    onb.on_setup(|| {
        mark();
        show(1);
    });
    onb.on_next(|| step_by(1));
    onb.on_back(|| step_by(-1));
    onb.on_sign_in(|| crate::account::open(false));
    let weak = w.as_weak();
    onb.on_browser(move || {
        if let Some(w) = weak.upgrade() {
            crate::account::press("browser-session", 1);
            go(&w, "settings:account:browser-session");
        }
    });
    let weak = w.as_weak();
    onb.on_tour_start(|| {
        mark();
        with_window(|w| {
            let onb = w.global::<crate::ui::Onb>();
            onb.set_tour(0);
            onb.set_phase(2);
        });
    });
    onb.on_move_music(|| crate::transfer::open_move(None));
    onb.on_taste(move || {
        if let Some(w) = weak.upgrade() {
            go(&w, "settings:account:music-taste");
        }
    });
    onb.on_toggle(|id| {
        crate::settings::toggle_entry(&id);
        refresh();
    });
    onb.on_crash(|| {
        prefs::put(CRASH_KEY, if crash_reports_on() { "0" } else { "1" });
        refresh();
    });
    onb.on_privacy(|| {
        if let Err(e) = open::that_detached(PRIVACY_URL) {
            zp::diag::warn(format!("[native] privacy page: {e}"));
        }
    });
    let weak = w.as_weak();
    onb.on_pick(move |id, x, y, width, height| {
        if let Some(w) = weak.upgrade() {
            crate::settings::open_select(&w, &id, [x, y, width, height]);
        }
    });
    if !legal() || !done() {
        show(if legal() { 1 } else { 0 });
    }
}
