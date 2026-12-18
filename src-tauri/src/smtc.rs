use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::AppHandle;

thread_local! {
    static MC: RefCell<Option<MediaControls>> = const { RefCell::new(None) };
    #[cfg(windows)]
    static MORE: RefCell<Option<more::Smtc>> = const { RefCell::new(None) };
}
static SHUFFLE: AtomicBool = AtomicBool::new(false);
// bity f64; silnik bez okna nie zna tempa i wysyła None, a wtedy zostaje ostatnie znane (0 = jeszcze żadne)
static RATE: AtomicU64 = AtomicU64::new(0);

// souvlaki zna tylko odtwarzanie i pozycję, więc tempo, losowanie i powtarzanie ustawiamy na tym samym obiekcie SMTC
#[cfg(windows)]
mod more {
    use super::{AppHandle, Ordering, SHUFFLE};
    use windows::Foundation::TypedEventHandler;
    pub use windows::Media::SystemMediaTransportControls as Smtc;
    use windows::Media::{
        AutoRepeatModeChangeRequestedEventArgs, MediaPlaybackAutoRepeatMode as Repeat,
        PlaybackRateChangeRequestedEventArgs, ShuffleEnabledChangeRequestedEventArgs,
    };
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;

    pub fn repeat_action(mode: Repeat) -> &'static str {
        match mode {
            Repeat::Track => "loop:one",
            Repeat::List => "loop:all",
            _ => "loop:off",
        }
    }

    pub(super) fn repeat_of(loop_mode: &str) -> Repeat {
        match loop_mode {
            "one" => Repeat::Track,
            "all" => Repeat::List,
            _ => Repeat::None,
        }
    }

    pub fn attach(hwnd: *mut std::ffi::c_void, app: &AppHandle) -> Option<Smtc> {
        let interop = windows_core::factory::<Smtc, ISystemMediaTransportControlsInterop>().ok()?;
        // SAFETY: hwnd to ukryte okno z host_window, a nieważny uchwyt kończy się tylko błędem HRESULT
        let smtc: Smtc = unsafe { interop.GetForWindow(HWND(hwnd)) }.ok()?;
        let a = app.clone();
        let rate =
            TypedEventHandler::<Smtc, PlaybackRateChangeRequestedEventArgs>::new(move |_, args| {
                let r = args.ok()?.RequestedPlaybackRate()?;
                crate::tray_action(&a, &format!("rate:{r}"));
                Ok(())
            });
        let a = app.clone();
        let shuffle = TypedEventHandler::<Smtc, ShuffleEnabledChangeRequestedEventArgs>::new(
            move |_, args| {
                if args.ok()?.RequestedShuffleEnabled()? != SHUFFLE.load(Ordering::SeqCst) {
                    crate::tray_action(&a, "toggle-shuffle");
                }
                Ok(())
            },
        );
        let a = app.clone();
        let repeat = TypedEventHandler::<Smtc, AutoRepeatModeChangeRequestedEventArgs>::new(
            move |_, args| {
                crate::tray_action(&a, repeat_action(args.ok()?.RequestedAutoRepeatMode()?));
                Ok(())
            },
        );
        smtc.PlaybackRateChangeRequested(&rate).ok()?;
        smtc.ShuffleEnabledChangeRequested(&shuffle).ok()?;
        smtc.AutoRepeatModeChangeRequested(&repeat).ok()?;
        Some(smtc)
    }

    /// souvlaki tylko ustawia okładkę, więc utwór bez własnej pokazywałby się z poprzednią.
    pub fn clear_cover(smtc: &Smtc) {
        let _ = smtc.DisplayUpdater().and_then(|d| d.SetThumbnail(None));
    }

    pub fn show(smtc: &Smtc, rate: f64, loop_mode: Option<&str>) {
        let _ = smtc.SetPlaybackRate(rate);
        let _ = smtc.SetShuffleEnabled(SHUFFLE.load(Ordering::SeqCst));
        if let Some(m) = loop_mode {
            let _ = smtc.SetAutoRepeatMode(repeat_of(m));
        }
    }
}
// usługa multimediów bywa niegotowa tuż po zalogowaniu, więc nieudany start ponawiamy co minutę, a nie raz na sesję
static TRIED_AT: Mutex<Option<Instant>> = Mutex::new(None);
const RETRY_INIT: Duration = Duration::from_secs(60);
static PLAYING: AtomicBool = AtomicBool::new(false);
// pozycja z ostatniej aktualizacji, z której liczymy przewijanie o krok z flyoutu Windows
static CLOCK: Mutex<Option<(f64, Instant, f64)>> = Mutex::new(None);
const SEEK_STEP: Duration = Duration::from_secs(10);

fn position_now() -> f64 {
    match *CLOCK.lock().unwrap_or_else(|p| p.into_inner()) {
        Some((at, since, rate)) if PLAYING.load(Ordering::SeqCst) => {
            at + since.elapsed().as_secs_f64() * rate
        }
        Some((at, ..)) => at,
        None => 0.0,
    }
}

fn seek_by(dir: SeekDirection, step: Duration) -> String {
    let step = step.as_secs_f64();
    let to = match dir {
        SeekDirection::Forward => position_now() + step,
        SeekDirection::Backward => position_now() - step,
    };
    format!("seek:{}", to.max(0.0))
}

#[derive(Clone, PartialEq, Default)]
struct Meta {
    title: String,
    artist: String,
    album: String,
    art: String,
    dur_ms: u64,
}
static LAST: Mutex<Option<Meta>> = Mutex::new(None);

fn hwnd(app: &AppHandle) -> Option<*mut std::ffi::c_void> {
    let _ = app;
    #[cfg(windows)]
    {
        host_window()
    }
    #[cfg(not(windows))]
    {
        Some(std::ptr::null_mut())
    }
}

// własne ukryte okno: przypięte do głównego znikało razem z nim po zwolnieniu okna w zasobniku
#[cfg(windows)]
fn host_window() -> Option<*mut std::ffi::c_void> {
    // ponowiony start nie może tworzyć kolejnego ukrytego okna
    static HOST: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    if let Some(h) = HOST.get() {
        return Some(*h as *mut std::ffi::c_void);
    }
    let h = new_host_window()?;
    Some(*HOST.get_or_init(|| h as usize) as *mut std::ffi::c_void)
}

#[cfg(windows)]
fn new_host_window() -> Option<*mut std::ffi::c_void> {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, RegisterClassW, WNDCLASSW,
    };
    let class: Vec<u16> = "ZenithMediaHost\0".encode_utf16().collect();
    // SAFETY: WNDCLASSW z zer jest poprawny, a class kończy się zerem i żyje przez rejestrację i tworzenie okna
    unsafe {
        let inst = GetModuleHandleW(std::ptr::null());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.hInstance = inst;
        wc.lpszClassName = class.as_ptr();
        wc.lpfnWndProc = Some(DefWindowProcW);
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            inst,
            std::ptr::null(),
        );
        (!h.is_null()).then_some(h)
    }
}

fn create(app: &AppHandle) -> Option<MediaControls> {
    let h = hwnd(app)?;
    let cfg = PlatformConfig {
        display_name: "Zenith",
        dbus_name: "zenith",
        hwnd: (!h.is_null()).then_some(h),
    };
    let mut mc = MediaControls::new(cfg)
        .map_err(|e| crate::diag::warn(format!("[Zenith] media controls unavailable: {e:?}")))
        .ok()?;
    let a = app.clone();
    mc.attach(move |ev| {
        let playing = PLAYING.load(Ordering::SeqCst);
        let has_track = LAST.lock().unwrap_or_else(|p| p.into_inner()).is_some();
        let act = match ev {
            MediaControlEvent::Toggle => Some("toggle-play".into()),
            MediaControlEvent::Play if !playing => Some("toggle-play".into()),
            MediaControlEvent::Pause | MediaControlEvent::Stop if playing => {
                Some("toggle-play".into())
            }
            MediaControlEvent::Next => Some("next".into()),
            MediaControlEvent::Previous => Some("prev".into()),
            // suwak we flyoucie Windows i w Centrum sterowania macOS
            MediaControlEvent::SetPosition(MediaPosition(at)) if has_track => {
                Some(format!("seek:{}", at.as_secs_f64()))
            }
            MediaControlEvent::SeekBy(dir, step) if has_track => Some(seek_by(dir, step)),
            MediaControlEvent::Seek(dir) if has_track => Some(seek_by(dir, SEEK_STEP)),
            MediaControlEvent::Raise => {
                crate::show_main_window(&a);
                None
            }
            _ => None,
        };
        if let Some(act) = act {
            crate::tray_action(&a, &act);
        }
    })
    .map_err(|e| crate::diag::warn(format!("[Zenith] media controls attach failed: {e:?}")))
    .ok()?;
    Some(mc)
}

fn apply(
    app: &AppHandle,
    meta: Option<Meta>,
    meta_changed: bool,
    playing: bool,
    position: f64,
    rate: f64,
    loop_mode: Option<String>,
) {
    MC.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            let mut tried = TRIED_AT.lock().unwrap_or_else(|p| p.into_inner());
            if tried.is_some_and(|at| at.elapsed() < RETRY_INIT) {
                return;
            }
            *tried = Some(Instant::now());
            drop(tried);
            *slot = create(app);
            #[cfg(windows)]
            if slot.is_some() {
                let more = hwnd(app).and_then(|h| more::attach(h, app));
                MORE.with(|m| *m.borrow_mut() = more);
            }
        }
        let Some(mc) = slot.as_mut() else { return };
        match &meta {
            Some(m) => {
                if meta_changed {
                    let art = crate::cover_cache::panel_art(&m.art);
                    #[cfg(windows)]
                    if art.is_none() {
                        MORE.with(|s| s.borrow().as_ref().map(more::clear_cover));
                    }
                    let _ = mc.set_metadata(MediaMetadata {
                        title: Some(&m.title),
                        artist: Some(&m.artist),
                        // pusty, a nie None, bo inaczej zostałby album poprzedniego utworu
                        album: Some(&m.album),
                        cover_url: art.as_deref(),
                        duration: (m.dur_ms > 0).then(|| Duration::from_millis(m.dur_ms)),
                    });
                }
                let progress = Some(MediaPosition(Duration::from_secs_f64(position.max(0.0))));
                let _ = mc.set_playback(if playing {
                    MediaPlayback::Playing { progress }
                } else {
                    MediaPlayback::Paused { progress }
                });
            }
            None => {
                let _ = mc.set_playback(MediaPlayback::Stopped);
            }
        }
        #[cfg(windows)]
        MORE.with(|m| {
            if let Some(smtc) = m.borrow().as_ref() {
                more::show(smtc, rate, loop_mode.as_deref());
            }
        });
        #[cfg(not(windows))]
        let _ = (rate, loop_mode);
    });
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn mpris_update(
    app: AppHandle,
    title: Option<String>,
    artist: Option<String>,
    art: Option<String>,
    playing: bool,
    position: f64,
    duration: f64,
    // SMTC i Centrum sterowania nie mają głośności aplikacji, więc zostaje ona tylko w MPRIS
    _volume: Option<f64>,
    rate: Option<f64>,
    loop_mode: Option<String>,
    shuffle: Option<bool>,
    track_id: Option<String>,
    album: Option<String>,
    _url: Option<String>,
) {
    PLAYING.store(playing, Ordering::SeqCst);
    if let Some(s) = shuffle {
        SHUFFLE.store(s, Ordering::SeqCst);
    }
    let rate = match rate.filter(|r| r.is_finite() && *r > 0.0) {
        Some(r) => {
            RATE.store(r.to_bits(), Ordering::SeqCst);
            r
        }
        None => Some(f64::from_bits(RATE.load(Ordering::SeqCst)))
            .filter(|r| *r > 0.0)
            .unwrap_or(1.0),
    };
    *CLOCK.lock().unwrap_or_else(|p| p.into_inner()) =
        Some((position.max(0.0), Instant::now(), rate));
    let meta = title.map(|title| Meta {
        title,
        artist: artist.unwrap_or_default(),
        album: album.unwrap_or_default(),
        art: art.unwrap_or_default(),
        dur_ms: (duration.max(0.0) * 1000.0) as u64,
    });
    if let Some(m) = &meta {
        let id = track_id.as_deref().unwrap_or_default();
        crate::notify::song(&app, id, &m.title, &m.artist, &m.art, playing);
    }
    let changed = {
        let mut last = LAST.lock().unwrap_or_else(|p| p.into_inner());
        let c = *last != meta;
        last.clone_from(&meta);
        c
    };
    if let Some(m) = meta.clone().filter(|_| changed) {
        let a = app.clone();
        crate::cover_cache::fetch_panel_art(&m.art.clone(), move || show_cover(&a, m));
    }
    let a = app.clone();
    let _ = app
        .run_on_main_thread(move || apply(&a, meta, changed, playing, position, rate, loop_mode));
}

// okładka doszła po danych utworu; gdy w międzyczasie ruszył inny, zostaje jego
fn show_cover(app: &AppHandle, m: Meta) {
    let a = app.clone();
    let _ = app.run_on_main_thread(move || {
        if LAST.lock().unwrap_or_else(|p| p.into_inner()).as_ref() != Some(&m) {
            return;
        }
        let playing = PLAYING.load(Ordering::SeqCst);
        let rate = f64::from_bits(RATE.load(Ordering::SeqCst));
        let rate = if rate > 0.0 { rate } else { 1.0 };
        apply(&a, Some(m), true, playing, position_now(), rate, None);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seek_steps_count_from_the_moving_position_and_stop_at_zero() {
        PLAYING.store(false, Ordering::SeqCst);
        *CLOCK.lock().unwrap() = Some((42.0, Instant::now(), 1.0));
        assert_eq!(seek_by(SeekDirection::Forward, SEEK_STEP), "seek:52");
        assert_eq!(
            seek_by(SeekDirection::Backward, Duration::from_secs(50)),
            "seek:0"
        );
        PLAYING.store(true, Ordering::SeqCst);
        *CLOCK.lock().unwrap() = Some((42.0, Instant::now() - Duration::from_secs(4), 1.5));
        assert!((position_now() - 48.0).abs() < 0.2);
        PLAYING.store(false, Ordering::SeqCst);
    }

    #[cfg(windows)]
    #[test]
    fn smtc_repeat_modes_match_the_app_loop_modes() {
        for m in ["off", "one", "all"] {
            assert_eq!(more::repeat_action(more::repeat_of(m)), format!("loop:{m}"));
        }
        let unknown = windows::Media::MediaPlaybackAutoRepeatMode(7);
        assert_eq!(more::repeat_action(unknown), "loop:off");
    }
}
