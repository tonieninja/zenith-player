use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[cfg(not(windows))]
thread_local! {
    static MC: std::cell::RefCell<Option<MediaControls>> = const { std::cell::RefCell::new(None) };
}
#[cfg(windows)]
static MC: Mutex<Option<MediaControls>> = Mutex::new(None);
#[cfg(windows)]
static MORE: Mutex<Option<more::Smtc>> = Mutex::new(None);
static SHUFFLE: AtomicBool = AtomicBool::new(false);
// bity f64; silnik bez okna nie zna tempa i wysyła None, a wtedy zostaje ostatnie znane (0 = jeszcze żadne)
static RATE: AtomicU64 = AtomicU64::new(0);

// souvlaki zna tylko odtwarzanie i pozycję, więc tempo, losowanie i powtarzanie ustawiamy na tym samym obiekcie SMTC
#[cfg(windows)]
mod more {
    use super::{Ordering, SHUFFLE};
    use windows::Foundation::TypedEventHandler;
    pub use windows::Media::SystemMediaTransportControls as Smtc;
    use windows::Media::{
        AutoRepeatModeChangeRequestedEventArgs, MediaPlaybackAutoRepeatMode as Repeat,
        PlaybackRateChangeRequestedEventArgs, ShuffleEnabledChangeRequestedEventArgs,
    };
    use windows::Storage::Streams::{IRandomAccessStream, RandomAccessStreamReference};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::WinRT::{
        CreateRandomAccessStreamOnFile, ISystemMediaTransportControlsInterop,
    };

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

    pub fn attach(hwnd: *mut std::ffi::c_void) -> Option<Smtc> {
        let interop = windows_core::factory::<Smtc, ISystemMediaTransportControlsInterop>().ok()?;
        // SAFETY: hwnd to ukryte okno z host_window, a nieważny uchwyt kończy się tylko błędem HRESULT
        let smtc: Smtc = unsafe { interop.GetForWindow(HWND(hwnd)) }.ok()?;
        let rate =
            TypedEventHandler::<Smtc, PlaybackRateChangeRequestedEventArgs>::new(move |_, args| {
                let r = args.ok()?.RequestedPlaybackRate()?;
                crate::tray_action(&format!("rate:{r}"));
                Ok(())
            });
        let shuffle = TypedEventHandler::<Smtc, ShuffleEnabledChangeRequestedEventArgs>::new(
            move |_, args| {
                if args.ok()?.RequestedShuffleEnabled()? != SHUFFLE.load(Ordering::SeqCst) {
                    crate::tray_action("toggle-shuffle");
                }
                Ok(())
            },
        );
        let repeat = TypedEventHandler::<Smtc, AutoRepeatModeChangeRequestedEventArgs>::new(
            move |_, args| {
                crate::tray_action(repeat_action(args.ok()?.RequestedAutoRepeatMode()?));
                Ok(())
            },
        );
        smtc.PlaybackRateChangeRequested(&rate).ok()?;
        smtc.ShuffleEnabledChangeRequested(&shuffle).ok()?;
        smtc.AutoRepeatModeChangeRequested(&repeat).ok()?;
        Some(smtc)
    }

    /// souvlaki nie zdejmuje poprzedniej okładki i czeka na plik.
    pub fn cover(smtc: &Smtc, file: Option<&str>) {
        let file = file.and_then(|f| {
            let f = windows_core::HSTRING::from(f.trim_start_matches("file://"));
            // SAFETY: f żyje przez wywołanie, a 0 to FileAccessMode::Read
            let s: IRandomAccessStream = unsafe { CreateRandomAccessStreamOnFile(&f, 0) }.ok()?;
            RandomAccessStreamReference::CreateFromStream(&s).ok()
        });
        let _ = smtc
            .DisplayUpdater()
            .and_then(|d| d.SetThumbnail(file.as_ref()));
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

fn hwnd() -> Option<*mut std::ffi::c_void> {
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

fn create() -> Option<MediaControls> {
    let h = hwnd()?;
    let cfg = PlatformConfig {
        display_name: "Zenith",
        dbus_name: "zenith",
        hwnd: (!h.is_null()).then_some(h),
    };
    let mut mc = MediaControls::new(cfg)
        .map_err(|e| crate::diag::warn(format!("[Zenith] media controls unavailable: {e:?}")))
        .ok()?;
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
                crate::host::show_main();
                None
            }
            _ => None,
        };
        if let Some(act) = act {
            crate::tray_action(&act);
        }
    })
    .map_err(|e| crate::diag::warn(format!("[Zenith] media controls attach failed: {e:?}")))
    .ok()?;
    Some(mc)
}

/// Zadania panelu multimediów po kolei, na Windows poza wątkiem okna: pierwszy utwór wczytuje biblioteki systemu
/// i zatrzymywał okno na 9 ms, a okładka każdego następnego na 2 ms.
fn later(job: impl FnOnce(&mut Option<MediaControls>) + Send + 'static) {
    #[cfg(windows)]
    crate::host::on_main(move || {
        // ukryte okno należy do wątku, który odbiera komunikaty
        if host_window().is_some() {
            aside(Box::new(move || {
                job(&mut MC.lock().unwrap_or_else(|p| p.into_inner()))
            }));
        }
    });
    #[cfg(not(windows))]
    crate::host::on_main(move || MC.with(|mc| job(&mut mc.borrow_mut())));
}

#[cfg(windows)]
fn aside(job: Box<dyn FnOnce() + Send>) {
    type Jobs = std::collections::VecDeque<Box<dyn FnOnce() + Send>>;
    /// kolejka i to, czy ktoś ją już opróżnia
    static JOBS: Mutex<(Jobs, bool)> = Mutex::new((Jobs::new(), false));
    let mut jobs = JOBS.lock().unwrap_or_else(|p| p.into_inner());
    jobs.0.push_back(job);
    if std::mem::replace(&mut jobs.1, true) {
        return;
    }
    crate::rt::spawn_blocking(|| loop {
        let next = {
            let mut jobs = JOBS.lock().unwrap_or_else(|p| p.into_inner());
            let next = jobs.0.pop_front();
            jobs.1 = next.is_some();
            next
        };
        let Some(job) = next else { return };
        // po panice kolejka zostałaby zajęta na zawsze, a panel stanąłby na jednym utworze
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
    });
}

fn apply(
    slot: &mut Option<MediaControls>,
    meta: Option<Meta>,
    meta_changed: bool,
    playing: bool,
    position: f64,
    rate: f64,
    loop_mode: Option<String>,
) {
    if slot.is_none() {
        let mut tried = TRIED_AT.lock().unwrap_or_else(|p| p.into_inner());
        if tried.is_some_and(|at| at.elapsed() < RETRY_INIT) {
            return;
        }
        *tried = Some(Instant::now());
        drop(tried);
        *slot = create();
        #[cfg(windows)]
        if slot.is_some() {
            let more = hwnd().and_then(more::attach);
            *MORE.lock().unwrap_or_else(|p| p.into_inner()) = more;
        }
    }
    let Some(mc) = slot.as_mut() else { return };
    match &meta {
        Some(m) => {
            if meta_changed {
                let art = crate::cover_cache::panel_art(&m.art);
                #[cfg(windows)]
                let art = match MORE.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
                    Some(smtc) => {
                        more::cover(smtc, art.as_deref());
                        None
                    }
                    None => art,
                };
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
    if let Some(smtc) = MORE.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
        more::show(smtc, rate, loop_mode.as_deref());
    }
    #[cfg(not(windows))]
    let _ = (rate, loop_mode);
}

#[allow(clippy::too_many_arguments)]
pub fn mpris_update(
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
        crate::notify::song(id, &m.title, &m.artist, &m.art, playing);
    }
    let changed = {
        let mut last = LAST.lock().unwrap_or_else(|p| p.into_inner());
        let c = *last != meta;
        last.clone_from(&meta);
        c
    };
    if let Some(m) = meta.clone().filter(|_| changed) {
        crate::cover_cache::fetch_panel_art(&m.art.clone(), move || show_cover(m));
    }
    later(move |mc| apply(mc, meta, changed, playing, position, rate, loop_mode));
}

// okładka doszła po danych utworu; gdy w międzyczasie ruszył inny, zostaje jego
fn show_cover(m: Meta) {
    later(move |mc| {
        if LAST.lock().unwrap_or_else(|p| p.into_inner()).as_ref() != Some(&m) {
            return;
        }
        let playing = PLAYING.load(Ordering::SeqCst);
        let rate = f64::from_bits(RATE.load(Ordering::SeqCst));
        let rate = if rate > 0.0 { rate } else { 1.0 };
        apply(mc, Some(m), true, playing, position_now(), rate, None);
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
    fn media_panel_jobs_keep_their_order() {
        let (tx, rx) = std::sync::mpsc::channel();
        for i in 0..200 {
            let tx = tx.clone();
            aside(Box::new(move || tx.send(i).unwrap()));
        }
        drop(tx);
        assert!(rx.iter().eq(0..200));
    }

    /// Ukryte okno należy do wątku okna, a sesję zakłada i odświeża inny.
    #[cfg(windows)]
    #[test]
    #[ignore = "na chwilę dodaje wpis do panelu multimediów"]
    fn media_panel_shows_a_session_made_beside_the_window_thread() {
        use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, PeekMessageW, PM_REMOVE,
        };
        host_window().unwrap();
        for title in ["Zenith panel 1", "Zenith panel 2"] {
            let (title, artist) = (title.to_string(), "Zenith".to_string());
            let song = Meta {
                title,
                artist,
                album: String::new(),
                art: String::new(),
                dur_ms: 60_000,
            };
            aside(Box::new(move || {
                apply(
                    &mut MC.lock().unwrap(),
                    Some(song),
                    true,
                    true,
                    1.0,
                    1.0,
                    None,
                )
            }));
        }
        let titles = || -> windows::core::Result<Vec<String>> {
            let all = Manager::RequestAsync()?.join()?.GetSessions()?;
            let title = |s: windows::Media::Control::GlobalSystemMediaTransportControlsSession| {
                Ok(s.TryGetMediaPropertiesAsync()?.join()?.Title()?.to_string())
            };
            all.into_iter().map(title).collect()
        };
        let until = Instant::now() + Duration::from_secs(5);
        while !titles().is_ok_and(|t| t.iter().any(|t| t == "Zenith panel 2")) {
            assert!(Instant::now() < until, "{:?}", titles());
            // SAFETY: MSG z zer jest poprawny, a kolejka komunikatów należy do tego wątku
            unsafe {
                let mut msg = std::mem::zeroed();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[cfg(windows)]
    #[test]
    fn media_panel_reads_the_cover_from_its_file() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, PeekMessageW, PM_REMOVE,
        };
        // serwer testów bywa bez panelu multimediów
        let Some(smtc) = new_host_window().and_then(more::attach) else {
            return;
        };
        let f = std::env::temp_dir().join(format!("zenith-panel-{}.jpg", std::process::id()));
        std::fs::write(&f, [7u8; 321]).unwrap();
        more::cover(&smtc, Some(&format!("file://{}", f.display())));
        let shown = || {
            let open = smtc.DisplayUpdater()?.Thumbnail()?.OpenReadAsync()?;
            // bez join(), bo w pełnym zestawie testów raz czekał bez końca; 0 to AsyncStatus::Started
            for _ in 0..500 {
                if open.Status()?.0 != 0 {
                    break;
                }
                // SAFETY: MSG z zer jest poprawny, a kolejka należy do tego wątku
                unsafe {
                    let mut msg = std::mem::zeroed();
                    while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                        DispatchMessageW(&msg);
                    }
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            open.GetResults()?.Size()
        };
        assert_eq!(shown(), Ok(321));
        more::cover(&smtc, None);
        assert!(shown().is_err());
        std::fs::remove_file(f).unwrap();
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
