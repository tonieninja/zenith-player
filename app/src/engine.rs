// Silnik pod oknem Slinta: zdarzenia i polecenia idą przez host::Ui.
use serde_json::Value;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use zenith_player_lib::host;

// ZENITH_APP_ID wymusza build.rs w każdym buildzie release; reszta dostaje dane kopii QA
pub const ID: &str = match option_env!("ZENITH_APP_ID") {
    Some(id) => id,
    None => "com.zenithplayer.qa",
};

/// Zdarzenie wewnętrzne: silnik prosi o pokazanie okna (zasobnik, klawisze multimedialne, powiadomienie).
pub const SHOW: &str = "zenith:show";

static VISIBLE: AtomicBool = AtomicBool::new(true);
static HIDES: AtomicU32 = AtomicU32::new(0);
static FOCUSED: AtomicBool = AtomicBool::new(false);

/// Wołane na wątku UI dla każdego zdarzenia silnika.
pub type Handler = fn(&str, &Value);

struct SlintUi {
    on_event: Handler,
}

impl host::Ui for SlintUi {
    fn emit(&self, _to: Option<&str>, event: &str, payload: Value) {
        let (f, event) = (self.on_event, event.to_string());
        let _ = slint::invoke_from_event_loop(move || match notice(&event, &payload) {
            Some(text) => crate::toast::push_for(&text, crate::toast::Tone::Error, 10_000),
            None => f(&event, &payload),
        });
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

/// Zdarzenia, które są samym komunikatem.
fn notice(event: &str, payload: &Value) -> Option<String> {
    let text = |key| zenith_player_lib::i18n::current().get(key).to_string();
    match event {
        "zaudio-no-device" => Some(text("audioNoDevice")),
        "zenith-scrobble-lost" => {
            Some(text("scrobbleLost").replace("{service}", payload.as_str().unwrap_or_default()))
        }
        _ => None,
    }
}

pub fn visible() -> bool {
    VISIBLE.load(Ordering::Relaxed)
}

pub fn set_visible(v: bool) {
    let was = VISIBLE.swap(v, Ordering::Relaxed);
    // zegary otwartych paneli stoją, dopóki okna nie widać
    if !was && v {
        let _ = slint::invoke_from_event_loop(|| {
            crate::shell::unpark();
            crate::settings::resume();
        });
    }
    if was && !v {
        let hide = HIDES.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = slint::invoke_from_event_loop(move || tidy(hide, 0));
    }
}

/// Porządki schowanego okna: po 2 s, 10 s i minucie, a potem co 5 minut, bo każdy utwór zostawia po sobie pamięć.
fn tidy(hide: u32, step: usize) {
    let wait = [2, 8, 50, 300][step.min(3)];
    slint::Timer::single_shot(std::time::Duration::from_secs(wait), move || {
        // zegar z poprzedniego schowania nie dotyczy tego, które trwa
        if visible() || HIDES.load(Ordering::Relaxed) != hide {
            return;
        }
        if step == 0 {
            // krótkie schowanie wraca od razu, bez składania strony od nowa
            give_back();
        } else {
            crate::shell::park();
            zenith_player_lib::rt::spawn_blocking(|| {
                zenith_player_lib::shrink_db();
                give_back();
                #[cfg(windows)]
                if !visible() {
                    page_out();
                }
            });
        }
        tidy(hide, step + 1);
    });
}

/// Zwolnione bloki zostają w stercie procesu, a schowany program ma je oddać systemowi.
fn give_back() {
    #[cfg(windows)]
    {
        use windows::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
        // HEAP_OPTIMIZE_RESOURCES_INFORMATION: wersja 1 i brak flag
        let info = [1u32, 0];
        // SAFETY: bez uchwytu dotyczy wszystkich stert, a struktura i rozmiar zgadzają się z dokumentacją
        let done = unsafe {
            HeapSetInformation(None, HeapOptimizeResources, Some((&raw const info).cast()), size_of_val(&info))
        };
        if let Err(e) = done {
            zenith_player_lib::diag::warn(format!("[zenith] unused memory stays with the process: {e}"));
        }
    }
    #[cfg(target_env = "gnu")]
    // SAFETY: tylko oddaje wolne strony
    unsafe {
        libc::malloc_trim(0);
    }
}

/// Oddaje systemowi strony, których schowany program nie używa; używane zaraz wracają.
#[cfg(windows)]
fn page_out() {
    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    // SAFETY: uchwyt własnego procesu, a para (-1, -1) tylko opróżnia zestaw roboczy
    if let Err(e) = unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) } {
        zenith_player_lib::diag::warn(format!("[zenith] unused pages stay in memory: {e}"));
    }
}

pub fn set_focused(v: bool) {
    FOCUSED.store(v, Ordering::Relaxed);
}

pub fn start(on_event: Handler) {
    host::install(ID, Box::new(SlintUi { on_event }));
    zenith_player_lib::start_engine();
}
