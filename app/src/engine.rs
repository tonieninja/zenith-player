use serde_json::Value;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use zenith_player_lib::host;

pub const ID: &str = match option_env!("ZENITH_APP_ID") {
    Some(id) => id,
    None => "com.zenithplayer.qa",
};

pub const SHOW: &str = "zenith:show";

static VISIBLE: AtomicBool = AtomicBool::new(true);
static HIDES: AtomicU32 = AtomicU32::new(0);
static FOCUSED: AtomicBool = AtomicBool::new(false);
static USED: AtomicBool = AtomicBool::new(true);
#[cfg(windows)]
static CUT: AtomicBool = AtomicBool::new(false);

pub type Handler = fn(&str, &Value);

struct SlintUi {
    on_event: Handler,
}

impl host::Ui for SlintUi {
    fn emit(&self, _to: Option<&str>, event: &str, payload: Value) {
        let (f, event) = (self.on_event, event.to_string());
        let _ = slint::invoke_from_event_loop(move || match notice(&event, &payload) {
            Some(text) => crate::notifications::toast::push_for(&text, crate::notifications::toast::Tone::Error, 10_000),
            None => f(&event, &payload),
        });
    }

    fn on_main(&self, f: Box<dyn FnOnce() + Send>) -> bool {
        slint::invoke_from_event_loop(f).is_ok()
    }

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
    if !was && v {
        #[cfg(windows)]
        crate::platform::process_startup::read_ahead();
        let _ = slint::invoke_from_event_loop(|| {
            crate::window::shell::unpark();
            crate::settings::resume();
        });
    }
    if was && !v {
        let hide = HIDES.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = slint::invoke_from_event_loop(move || tidy(hide, 0, None));
    }
}

fn tidy(hide: u32, step: usize, low: Option<usize>) {
    let wait = [2, 8, 50, 60][step.min(3)];
    slint::Timer::single_shot(std::time::Duration::from_secs(wait), move || {
        if visible() || HIDES.load(Ordering::Relaxed) != hide {
            return;
        }
        if step > 2 {
            #[cfg(windows)]
            let set = (!crate::window::mini_player::shown()).then(|| crate::diagnostics::frame_meter::memory().set);
            #[cfg(not(windows))]
            let set = None;
            if !grown(step, set, low) {
                return tidy(hide, step + 1, set.map(|now| low.map_or(now, |l| l.min(now))));
            }
        }
        if step == 0 {
            give_back();
        } else {
            crate::window::shell::park();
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

fn grown(minute: usize, set: Option<usize>, low: Option<usize>) -> bool {
    match set {
        Some(now) => low.is_some_and(|l| now > l + (2 << 20)),
        None => minute.is_multiple_of(5),
    }
}

fn give_back() {
    #[cfg(windows)]
    {
        use windows::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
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

#[cfg(any(windows, test))]
fn scarce(free: u64, was: bool) -> bool {
    free < if was { 3 << 29 } else { 1 << 30 }
}

#[cfg(windows)]
fn free_memory() -> u64 {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(status: *mut [u64; 8]) -> i32;
    }
    let mut status = [64, 0, 0, 0, 0, 0, 0, 0];
    // SAFETY: tablica ma rozmiar i wyrównanie tej struktury
    unsafe { GlobalMemoryStatusEx(&mut status) };
    status[2]
}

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
    let moving = i_slint_core::animations::CURRENT_ANIMATION_DRIVER.with(|d| d.has_active_animations());
    !moving && !i_slint_backend_winit::frame_due() && !USED.load(Ordering::Relaxed)
}

#[cfg(any(windows, test))]
const PAGE: usize = 4096;

#[cfg(windows)]
fn resident(set: usize) -> Vec<usize> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn K32QueryWorkingSet(process: windows::Win32::Foundation::HANDLE, pages: *mut usize, size: u32) -> i32;
    }
    let mut pages = vec![0usize; set / PAGE + 2048];
    let size = size_of_val(&pages[..]) as u32;
    // SAFETY: uchwyt własnego procesu, a bufor ma podany rozmiar
    if unsafe { K32QueryWorkingSet(windows::Win32::System::Threading::GetCurrentProcess(), pages.as_mut_ptr(), size) } == 0 {
        return Vec::new();
    }
    pages.truncate(pages[0] + 1);
    pages.drain(1..).map(|p| p & !(PAGE - 1)).collect()
}

#[cfg(any(windows, test))]
fn run(pages: &[usize]) -> usize {
    1 + pages.windows(2).take(255).take_while(|p| p[1] - p[0] == PAGE).count()
}

#[cfg(windows)]
fn page_away(pages: Vec<usize>, mut at: usize) {
    if !calm() {
        return CUT.store(true, Ordering::Relaxed);
    }
    let began = std::time::Instant::now();
    while began.elapsed().as_micros() < 1000 {
        let Some(&from) = pages.get(at) else { return };
        let n = run(&pages[at..]);
        // SAFETY: stron nikt nie zablokował, więc wywołanie tylko zdejmuje je z zestawu roboczego
        let _ = unsafe { windows::Win32::System::Memory::VirtualUnlock(from as *const _, n * PAGE) };
        at += n;
    }
    slint::Timer::single_shot(std::time::Duration::ZERO, move || page_away(pages, at));
}

#[cfg(any(windows, test))]
const ROOM: usize = 60 << 20;

#[cfg(any(windows, test))]
fn crowded(set: usize, own: usize, low: &mut Option<usize>) -> bool {
    let go = own < ROOM && low.is_none_or(|l| set > l.saturating_add(4 << 20));
    *low = Some(if go { usize::MAX } else { low.map_or(set, |l| l.min(set)) });
    go
}

#[cfg(any(windows, test))]
fn fits(own: usize) -> bool {
    own < ROOM / 4 * 3
}

pub fn used(ev: &winit::event::WindowEvent) {
    use winit::event::WindowEvent::*;
    if matches!(ev, CursorMoved { .. } | MouseWheel { .. } | MouseInput { .. } | KeyboardInput { .. } | Touch(_) | Focused(true)) {
        touched();
    }
}

pub fn touched() {
    USED.store(true, Ordering::Relaxed);
    crate::player::player_bar::stir();
}

#[cfg(any(windows, test))]
const LOADED: u32 = 19;

#[cfg(any(windows, test))]
fn due(quiet: u32) -> bool {
    quiet >= 30 && quiet.is_multiple_of(10)
}

#[cfg(windows)]
fn keep_small(mut quiet: u32, limited: bool, mut low: Option<usize>, song: String) {
    let m = crate::diagnostics::frame_meter::memory();
    let fits = fits(m.private) && !scarce(free_memory(), !limited);
    cap(|c| c.fits = fits);
    quiet = if USED.swap(false, Ordering::Relaxed) { 0 } else { quiet.saturating_add(1) };
    let id = |q: &[Value], i: usize| q.get(i).and_then(|t| t["id"].as_str()).unwrap_or_default().to_string();
    let now = zenith_player_lib::native_audio::headless::with_queue(id);
    let changed = now != song && (visible() || crate::window::mini_player::shown());
    if changed {
        quiet = quiet.min(LOADED);
    }
    if CUT.swap(false, Ordering::Relaxed) || quiet == 0 || changed {
        low = None;
    }
    if due(quiet) && calm() {
        if quiet % 300 == 30 {
            zenith_player_lib::rt::spawn_blocking(give_back);
        }
        let ours = visible() || crate::window::mini_player::shown() || quiet < 40 || !crate::player::queue::playing();
        if ours && !scarce(free_memory(), true) && crowded(m.set, m.private, &mut low) {
            page_away(resident(m.set), 0);
        }
    }
    slint::Timer::single_shot(std::time::Duration::from_secs(1), move || keep_small(quiet, fits, low, now));
}

#[cfg(any(windows, test))]
struct Cap {
    fits: bool,
    films: u32,
    on: bool,
}

#[cfg(any(windows, test))]
impl Cap {
    fn turn(&mut self) -> Option<bool> {
        let on = self.fits && self.films == 0;
        (std::mem::replace(&mut self.on, on) != on).then_some(on)
    }
}

#[cfg(windows)]
fn cap(change: impl FnOnce(&mut Cap)) {
    static CAP: std::sync::Mutex<Cap> = std::sync::Mutex::new(Cap { fits: false, films: 0, on: false });
    let mut c = CAP.lock().unwrap_or_else(|p| p.into_inner());
    change(&mut c);
    if let Some(on) = c.turn() {
        limit(on);
    }
}

#[cfg(windows)]
pub(crate) struct Roomy(());

#[cfg(windows)]
impl Roomy {
    pub fn new() -> Self {
        cap(|c| c.films += 1);
        Roomy(())
    }
}

#[cfg(windows)]
impl Drop for Roomy {
    fn drop(&mut self) {
        cap(|c| c.films -= 1);
    }
}

#[cfg(windows)]
fn limit(on: bool) {
    use windows::Win32::System::{Memory::*, Threading::GetCurrentProcess};
    let max = if on { QUOTA_LIMITS_HARDWS_MAX_ENABLE } else { QUOTA_LIMITS_HARDWS_MAX_DISABLE };
    let flags = max | QUOTA_LIMITS_HARDWS_MIN_DISABLE;
    // SAFETY: uchwyt własnego procesu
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
        assert!(crowded(61 * mb, 50 * mb, &mut None) && !fits(50 * mb));
        assert!(!crowded(1200 * mb, 1100 * mb, &mut None) && !fits(1100 * mb));
        assert!(fits(35 * mb));
    }

    #[test]
    fn a_film_that_needs_room_lifts_the_limit_and_the_last_one_brings_it_back() {
        let mut c = Cap { fits: true, films: 0, on: false };
        assert_eq!(c.turn(), Some(true));
        let films = [1, 2, 1, 0].map(|n| {
            c.films = n;
            c.turn()
        });
        assert_eq!(films, [Some(false), None, None, Some(true)]);
        (c.films, c.fits) = (1, false);
        assert_eq!(c.turn(), Some(false));
        c.films = 0;
        assert_eq!(c.turn(), None, "a program that outgrew the limit stays without it");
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
