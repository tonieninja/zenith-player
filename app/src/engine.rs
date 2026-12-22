// Silnik z src-tauri pod oknem Slinta: zdarzenia i polecenia idą przez host::Ui, bez Tauri.
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use zenith_player_lib::host;

// shortcut: dane kopii QA do wydania 5.0.0, którego build ustawia ZENITH_APP_ID=com.zenithplayer.desktop
pub const ID: &str = match option_env!("ZENITH_APP_ID") {
    Some(id) => id,
    None => "com.zenithplayer.qa",
};

/// Zdarzenie wewnętrzne: silnik prosi o pokazanie okna (zasobnik, klawisze multimedialne, powiadomienie).
pub const SHOW: &str = "zenith:show";

static VISIBLE: AtomicBool = AtomicBool::new(true);
static FOCUSED: AtomicBool = AtomicBool::new(false);

/// Wołane na wątku UI dla każdego zdarzenia silnika.
pub type Handler = fn(&str, &Value);

struct SlintUi {
    on_event: Handler,
}

impl host::Ui for SlintUi {
    fn emit(&self, _to: Option<&str>, event: &str, payload: Value) {
        let (f, event) = (self.on_event, event.to_string());
        let _ = slint::invoke_from_event_loop(move || f(&event, &payload));
    }

    fn on_main(&self, f: Box<dyn FnOnce() + Send>) -> bool {
        slint::invoke_from_event_loop(f).is_ok()
    }

    // jedno okno, które nie śpi, więc nie ma czego budzić ani na co czekać
    fn deliver(&self, event: &'static str, payload: &str, _wake: bool) {
        self.emit(Some("main"), event, Value::String(payload.into()));
    }

    fn show_main(&self) {
        self.emit(Some("main"), SHOW, Value::Null);
    }

    fn main_visible(&self) -> bool {
        VISIBLE.load(Ordering::Relaxed)
    }

    fn main_focused(&self) -> bool {
        FOCUSED.load(Ordering::Relaxed)
    }
}

pub fn visible() -> bool {
    VISIBLE.load(Ordering::Relaxed)
}

pub fn set_visible(v: bool) {
    // zegary otwartych paneli stoją, dopóki okna nie widać
    if !VISIBLE.swap(v, Ordering::Relaxed) && v {
        let _ = slint::invoke_from_event_loop(crate::settings::resume);
    }
}

pub fn set_focused(v: bool) {
    FOCUSED.store(v, Ordering::Relaxed);
}

pub fn start(on_event: Handler) {
    host::install(ID, Box::new(SlintUi { on_event }));
    // przed pierwszym klientem HTTP, bo każdy bierze proxy tylko przy powstaniu
    zenith_player_lib::proxy_init(ID);
    zenith_player_lib::start_engine();
}
