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
static USED: AtomicBool = AtomicBool::new(true);
// oddawanie stron przerwał ruch, więc następna chwila spokoju zaczyna je od nowa
#[cfg(windows)]
static CUT: AtomicBool = AtomicBool::new(false);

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
        #[cfg(windows)]
        crate::harden::read_ahead();
        let _ = slint::invoke_from_event_loop(|| {
            crate::shell::unpark();
            crate::settings::resume();
        });
    }
    if was && !v {
        let hide = HIDES.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = slint::invoke_from_event_loop(move || tidy(hide, 0, None));
    }
}

/// Porządki schowanego okna: po 2 s, 10 s i minucie, a potem gdy przybyło pamięci, bo każdy utwór coś zostawia.
/// `low` to pamięć programu z minuty po poprzednich, czyli same strony w ciągłym użyciu.
fn tidy(hide: u32, step: usize, low: Option<usize>) {
    let wait = [2, 8, 50, 60][step.min(3)];
    slint::Timer::single_shot(std::time::Duration::from_secs(wait), move || {
        // zegar z poprzedniego schowania nie dotyczy tego, które trwa
        if visible() || HIDES.load(Ordering::Relaxed) != hide {
            return;
        }
        if step > 2 {
            #[cfg(windows)]
            let set = (!crate::mini::shown()).then(|| crate::frames::memory().set);
            #[cfg(not(windows))]
            let set = None;
            if !grown(step, set, low) {
                return tidy(hide, step + 1, set.map(|now| low.map_or(now, |l| l.min(now))));
            }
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
        tidy(hide, step + 1, None);
    });
}

/// Czy sprzątać w tej minucie. Bez pomiaru co 5 minut: poza Windows albo z ruszającym się mini odtwarzaczem.
fn grown(minute: usize, set: Option<usize>, low: Option<usize>) -> bool {
    match set {
        Some(now) => low.is_some_and(|l| now > l + (2 << 20)),
        None => minute.is_multiple_of(5),
    }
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

/// Gdy komputerowi brakuje pamięci, oddane strony lądują na dysku, a okno po powrocie czeka na nie kilka sekund.
#[cfg(any(windows, test))]
fn scarce(free: u64, was: bool) -> bool {
    // koniec niedoboru jest wyżej niż początek, inaczej limit przełączałby się co sekundę
    free < if was { 3 << 29 } else { 1 << 30 }
}

#[cfg(windows)]
fn free_memory() -> u64 {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(status: *mut [u64; 8]) -> i32;
    }
    // MEMORYSTATUSEX: rozmiar 64 na początku, a wolna pamięć w trzecim polu; błąd zostawia zero
    let mut status = [64, 0, 0, 0, 0, 0, 0, 0];
    // SAFETY: tablica ma rozmiar i wyrównanie tej struktury
    unsafe { GlobalMemoryStatusEx(&mut status) };
    status[2]
}

/// Oddaje systemowi strony, których program nie używa; używane zaraz wracają.
#[cfg(windows)]
fn page_out() {
    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    if scarce(free_memory(), true) {
        return;
    }
    // SAFETY: uchwyt własnego procesu, a para (-1, -1) tylko opróżnia zestaw roboczy
    if let Err(e) = unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) } {
        zenith_player_lib::diag::warn(format!("[zenith] unused pages stay in memory: {e}"));
    }
}

#[cfg(windows)]
fn calm() -> bool {
    // także bez ręki na myszy oddanie stron w trakcie ruchu, np. tekstu utworu, gubi do kilku klatek
    let moving = i_slint_core::animations::CURRENT_ANIMATION_DRIVER.with(|d| d.has_active_animations());
    !moving && !i_slint_backend_winit::frame_due() && !USED.load(Ordering::Relaxed)
}

#[cfg(any(windows, test))]
const PAGE: usize = 4096;

/// Adresy stron programu obecnych w pamięci, rosnąco. Pytanie o wszystkie zajęte adresy (300 MB bibliotek i krojów)
/// trwało 25 ms, a ta lista 1–2 ms.
#[cfg(windows)]
fn resident(set: usize) -> Vec<usize> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn K32QueryWorkingSet(process: windows::Win32::Foundation::HANDLE, pages: *mut usize, size: u32) -> i32;
    }
    // liczba stron i one same, z zapasem na te, które dojdą w trakcie
    let mut pages = vec![0usize; set / PAGE + 2048];
    let size = size_of_val(&pages[..]) as u32;
    // SAFETY: uchwyt własnego procesu, a bufor ma podany rozmiar
    if unsafe { K32QueryWorkingSet(windows::Win32::System::Threading::GetCurrentProcess(), pages.as_mut_ptr(), size) } == 0 {
        return Vec::new();
    }
    pages.truncate(pages[0] + 1);
    // dolne 12 bitów to opis strony
    pages.drain(1..).map(|p| p & !(PAGE - 1)).collect()
}

/// Ile stron od początku leży jedna za drugą, najwyżej 1 MB.
#[cfg(any(windows, test))]
fn run(pages: &[usize]) -> usize {
    1 + pages.windows(2).take(255).take_while(|p| p[1] - p[0] == PAGE).count()
}

/// Jak `page_out`, ale przy oknie na ekranie: strony od `at` po 1 ms naraz, bo całość naraz zatrzymuje je na 50 ms.
#[cfg(windows)]
fn page_away(pages: Vec<usize>, mut at: usize) {
    if !calm() {
        return CUT.store(true, Ordering::Relaxed);
    }
    let began = std::time::Instant::now();
    while began.elapsed().as_micros() < 1000 {
        let Some(&from) = pages.get(at) else { return };
        let n = run(&pages[at..]);
        // SAFETY: stron nikt nie zablokował, więc wywołanie tylko zdejmuje je z zestawu roboczego i zgłasza błąd
        let _ = unsafe { windows::Win32::System::Memory::VirtualUnlock(from as *const _, n * PAGE) };
        at += n;
    }
    slint::Timer::single_shot(std::time::Duration::ZERO, move || page_away(pages, at));
}

/// Tyle bajtów wolno zająć programowi, licząc wszystko: dane, kod i biblioteki.
#[cfg(any(windows, test))]
const ROOM: usize = 60 << 20;

/// Czy oddać teraz strony: pierwszy raz w każdej ciszy, a potem gdy przybyło 4 MB ponad `low`, czyli zestaw
/// z chwili po poprzednim oddaniu.
#[cfg(any(windows, test))]
fn crowded(set: usize, own: usize, low: &mut Option<usize>) -> bool {
    let go = own < ROOM && low.is_none_or(|l| set > l.saturating_add(4 << 20));
    *low = Some(if go { usize::MAX } else { low.map_or(set, |l| l.min(set)) });
    go
}

/// Pod limitem mniejszym niż potrzeba praca zwalnia dziesięć razy, więc duże własne dane go zdejmują.
#[cfg(any(windows, test))]
fn fits(own: usize) -> bool {
    own < ROOM / 4 * 3
}

/// Mysz, klawiatura albo dotyk w którymś oknie programu.
pub fn used(ev: &winit::event::WindowEvent) {
    use winit::event::WindowEvent::*;
    if matches!(ev, CursorMoved { .. } | MouseWheel { .. } | MouseInput { .. } | KeyboardInput { .. } | Touch(_) | Focused(true)) {
        touched();
    }
}

pub fn touched() {
    USED.store(true, Ordering::Relaxed);
}

/// Tyle sekund ciszy liczy się po zmianie utworu, więc strony oddaje dopiero 11 s po niej, gdy wszystko już wczytane.
#[cfg(any(windows, test))]
const LOADED: u32 = 19;

/// Oddane strony wracają przy pierwszej klatce i opóźniają ją o 3 ms, więc okno w użyciu ich nie oddaje.
#[cfg(any(windows, test))]
fn due(quiet: u32) -> bool {
    quiet >= 30 && quiet.is_multiple_of(10)
}

/// Limit sprawdza co sekundę, żeby rosnące dane długo pod nim nie stały; `quiet` to sekundy bez ruchu w oknie,
/// a `low` opisuje `crowded`.
#[cfg(windows)]
fn keep_small(mut quiet: u32, limited: bool, mut low: Option<usize>, song: String) {
    let m = crate::frames::memory();
    let fits = fits(m.private) && !scarce(free_memory(), !limited);
    if fits != limited {
        limit(fits);
    }
    quiet = if USED.swap(false, Ordering::Relaxed) { 0 } else { quiet.saturating_add(1) };
    let id = |q: &[Value], i: usize| q.get(i).and_then(|t| t["id"].as_str()).unwrap_or_default().to_string();
    let now = zenith_player_lib::native_audio::headless::with_queue(id);
    // zmiana utworu zaraz po oddaniu stron podnosiła `low` o wszystko, co wczytała, i nadmiar zostawał do jego końca
    let changed = now != song && (visible() || crate::mini::shown());
    if changed {
        quiet = quiet.min(LOADED);
    }
    if CUT.swap(false, Ordering::Relaxed) || quiet == 0 || changed {
        low = None;
    }
    if due(quiet) && calm() {
        // start i każdy utwór zostawiają w stercie kilka MB wolnych bloków
        if quiet % 300 == 30 {
            zenith_player_lib::rt::spawn_blocking(give_back);
        }
        // przy graniu schowane okno sprząta potem sam `tidy`; oba naraz wyrzucały strony, które zaraz wracały
        let ours = visible() || crate::mini::shown() || quiet < 40 || !crate::queue::playing();
        if ours && !scarce(free_memory(), true) && crowded(m.set, m.private, &mut low) {
            page_away(resident(m.set), 0);
        }
    }
    slint::Timer::single_shot(std::time::Duration::from_secs(1), move || keep_small(quiet, fits, low, now));
}

/// Powyżej limitu system sam wymienia strony tego programu, zamiast dokładać nowe.
#[cfg(windows)]
fn limit(on: bool) {
    use windows::Win32::System::{Memory::*, Threading::GetCurrentProcess};
    let max = if on { QUOTA_LIMITS_HARDWS_MAX_ENABLE } else { QUOTA_LIMITS_HARDWS_MAX_DISABLE };
    let flags = max | QUOTA_LIMITS_HARDWS_MIN_DISABLE;
    // SAFETY: uchwyt własnego procesu; 200 KB to domyślna dolna granica, której nic nie wymusza
    if let Err(e) = unsafe { SetProcessWorkingSetSizeEx(GetCurrentProcess(), 200 << 10, ROOM, flags) } {
        zenith_player_lib::diag::warn(format!("[zenith] no limit on memory in use: {e}"));
    }
}

pub fn set_focused(v: bool) {
    FOCUSED.store(v, Ordering::Relaxed);
}

pub fn focused() -> bool {
    FOCUSED.load(Ordering::Relaxed)
}

pub fn start(on_event: Handler) {
    host::install(ID, Box::new(SlintUi { on_event }));
    zenith_player_lib::start_engine();
    #[cfg(windows)]
    keep_small(0, false, None, String::new());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_go_back_only_after_half_a_minute_without_input() {
        assert!(!due(0) && !due(29) && due(30) && !due(31) && due(40));
        assert_eq!((1..60).find(|s| due(LOADED + s)), Some(11), "po zmianie utworu");
    }

    #[test]
    fn only_a_program_with_little_data_of_its_own_is_kept_small() {
        let mb = 1 << 20;
        assert!(crowded(36 * mb, 25 * mb, &mut None));
        // po zdjęciu limitu dalej obowiązuje 60 MB
        assert!(crowded(61 * mb, 50 * mb, &mut None) && !fits(50 * mb));
        assert!(!crowded(1200 * mb, 1100 * mb, &mut None) && !fits(1100 * mb));
        assert!(fits(35 * mb));
    }

    #[test]
    fn a_quiet_window_gives_pages_back_once_and_then_only_after_it_has_grown() {
        let mb = 1 << 20;
        let mut low = None;
        let sets = [36, 21, 24, 25, 26, 20].map(|set| crowded(set * mb, 25 * mb, &mut low));
        assert_eq!(sets, [true, false, false, false, true, false]);
    }

    #[test]
    fn only_pages_next_to_each_other_go_back_together() {
        let at = |n: usize| 0x10000 + n * 4096;
        assert_eq!(run(&[at(0)]), 1);
        assert_eq!(run(&[at(0), at(1), at(2), at(4)]), 3);
        assert_eq!(run(&(0..400).map(at).collect::<Vec<_>>()), 256);
    }

    #[test]
    fn a_hidden_program_is_tidied_only_after_it_has_grown() {
        let mb = 1 << 20;
        assert!(!grown(3, Some(16 * mb), None), "pierwsza minuta mierzy, ile naprawdę potrzeba");
        assert!(!grown(4, Some(17 * mb), Some(16 * mb)) && grown(5, Some(19 * mb), Some(16 * mb)));
        assert!(!grown(4, None, None) && grown(5, None, None));
    }

    #[test]
    fn a_computer_short_of_memory_keeps_the_pages_until_it_has_clearly_more() {
        let mb = 1 << 20;
        assert!(scarce(684 * mb, false) && !scarce(1100 * mb, false));
        assert!(scarce(1100 * mb, true) && !scarce(1600 * mb, true));
    }
}
