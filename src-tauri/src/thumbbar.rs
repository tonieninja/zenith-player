#[tauri::command]
pub fn thumbbar_update(window: tauri::WebviewWindow, on: bool, playing: bool) {
    #[cfg(windows)]
    imp::update(&window, on, playing);
    #[cfg(not(windows))]
    let _ = (window, on, playing);
}

/// Napisy przycisków i listy zadań po zmianie języka.
pub fn relabel(app: &tauri::AppHandle) {
    #[cfg(windows)]
    imp::relabel(app);
    #[cfg(not(windows))]
    let _ = app;
}

/// Postęp utworu w sekundach na przycisku paska zadań; `total` 0 zdejmuje pasek i plakietkę pauzy.
#[tauri::command]
pub fn thumbbar_progress(window: tauri::WebviewWindow, done: u64, total: u64) {
    #[cfg(windows)]
    imp::progress(&window, done, total);
    #[cfg(not(windows))]
    let _ = (window, done, total);
}

#[cfg(windows)]
pub use imp::{headless_cover, headless_playing, iconic};

#[cfg(windows)]
mod imp {
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use std::sync::{Mutex, OnceLock};
    use tauri::Emitter;
    use windows::core::{w, Interface, BOOL, HSTRING, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Dwm::{
        DwmInvalidateIconicBitmaps, DwmSetIconicLivePreviewBitmap, DwmSetIconicThumbnail,
        DwmSetWindowAttribute, DWMWA_FORCE_ICONIC_REPRESENTATION, DWMWA_HAS_ICONIC_BITMAP,
    };
    use windows::Win32::Graphics::Gdi::{
        CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use windows::Win32::Storage::EnhancedStorage::PKEY_Title;
    use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PROPVARIANT};
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::System::Variant::VT_LPWSTR;
    use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{
        DefSubclassProc, DestinationList, EnumerableObjectCollection, ICustomDestinationList,
        IShellLinkW, ITaskbarList3, RemoveWindowSubclass, SHStrDupW, SetWindowSubclass, ShellLink,
        TaskbarList, TBPF_NOPROGRESS, TBPF_NORMAL, TBPF_PAUSED, THBF_ENABLED, THBF_HIDDEN,
        THBN_CLICKED, THB_FLAGS, THB_ICON, THB_TOOLTIP, THUMBBUTTON,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIcon, GetSystemMetrics, GetWindowPlacement, RegisterWindowMessageW, HICON,
        SM_CXSMICON, WINDOWPLACEMENT, WM_COMMAND, WM_DWMSENDICONICLIVEPREVIEWBITMAP,
        WM_DWMSENDICONICTHUMBNAIL, WM_NCDESTROY,
    };

    const ACTIONS: [(u32, &str); 3] = [(0x5A00, "prev"), (0x5A01, "toggle-play"), (0x5A02, "next")];

    #[derive(Default)]
    struct State {
        hwnd: isize,
        list: Option<ITaskbarList3>,
        added: bool,
        on: bool,
        playing: bool,
        // poprzedni, odtwórz, pauza, następny, opis plakietki pauzy
        tips: [String; 5],
        icons: Option<[HICON; 4]>,
        app: Option<tauri::AppHandle>,
        // sekundy (zagrane, całość) i to, co już pokazano jako pauzę, żeby nie migać plakietką co sekundę
        progress: (u64, u64),
        badge: Option<HICON>,
        shown_paused: Option<bool>,
        // None to lista jeszcze nie zsynchronizowana w tym procesie
        jump: Option<Option<[String; 3]>>,
    }

    thread_local! {
        // tylko wątek okna: tam przychodzą komunikaty i tam działa COM paska zadań
        static ST: RefCell<State> = RefCell::new(State::default());
    }

    static APP: OnceLock<tauri::AppHandle> = OnceLock::new();
    // okno zminimalizowane bez WebView: zamiast pustego zrzutu DWM dostaje od nas okładkę (url, jpeg)
    static ICONIC: AtomicIsize = AtomicIsize::new(0);
    static COVER: Mutex<(String, Option<Vec<u8>>)> = Mutex::new((String::new(), None));

    /// Tylko z wątku okna; włącza się przy zwolnieniu WebView, wyłącza przy jego odbudowie.
    pub fn iconic(app: &tauri::AppHandle, hwnd: isize, on: bool) {
        let _ = APP.set(app.clone());
        ICONIC.store(if on { hwnd } else { 0 }, Ordering::SeqCst);
        let (h, v) = (HWND(hwnd as _), BOOL::from(on));
        // SAFETY: wątek okna, czego wymaga SetWindowSubclass; atrybut dostaje wskaźnik na BOOL i jego 4 bajty
        unsafe {
            if on {
                let _ = SetWindowSubclass(h, Some(on_msg), 0x5A, 0);
            }
            for a in [DWMWA_FORCE_ICONIC_REPRESENTATION, DWMWA_HAS_ICONIC_BITMAP] {
                let _ = DwmSetWindowAttribute(h, a, (&v as *const BOOL).cast(), 4);
            }
            if on {
                let _ = DwmInvalidateIconicBitmaps(h);
            }
        }
    }

    pub fn headless_cover(url: &str) {
        if ICONIC.load(Ordering::SeqCst) == 0 {
            return;
        }
        {
            let Ok(mut c) = COVER.lock() else { return };
            if c.0 == url {
                return;
            }
            *c = (url.to_string(), None);
        }
        if url.is_empty() {
            return;
        }
        let url = url.to_string();
        tauri::async_runtime::spawn(async move {
            let jpeg = crate::cover_cache::get(544, url.clone()).await.ok();
            match COVER.lock() {
                Ok(mut c) if c.0 == url => c.1 = jpeg,
                _ => return,
            }
            let h = ICONIC.load(Ordering::SeqCst);
            if h != 0 {
                // SAFETY: bez wskaźników; nieaktualny HWND kończy się błędem DWM
                let _ = unsafe { DwmInvalidateIconicBitmaps(HWND(h as _)) };
            }
        });
    }

    // bez WebView nikt nie woła thumbbar_update, więc stan play/pauza przychodzi z silnika
    pub fn headless_playing(playing: bool) {
        let Some(app) = APP.get() else { return };
        let _ = app.run_on_main_thread(move || {
            ST.with(|c| {
                if let Ok(mut s) = c.try_borrow_mut() {
                    if s.on && s.playing != playing {
                        s.playing = playing;
                        let _ = apply(&mut s);
                    }
                }
            })
        });
    }

    fn send_cover(hwnd: HWND, live: bool, lp: LPARAM) {
        let Some(jpeg) = COVER.lock().ok().and_then(|c| c.1.clone()) else {
            return;
        };
        let (w, h) = if live {
            let mut p = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            // SAFETY: p ma ustawione length i żyje przez całe wywołanie
            let _ = unsafe { GetWindowPlacement(hwnd, &mut p) };
            let r = p.rcNormalPosition;
            (r.right - r.left, r.bottom - r.top)
        } else {
            ((lp.0 >> 16) as i32 & 0xFFFF, lp.0 as i32 & 0xFFFF)
        };
        let fit = |v: i32| v.clamp(1, 4096) as u32;
        let Some((w, h, bgra)) = super::cover_bgra(&jpeg, fit(w), fit(h), live) else {
            return;
        };
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: DIB 32 bpp w×h ma tyle bajtów co bgra z cover_bgra; DWM kopiuje bitmapę, więc usuwamy ją raz
        unsafe {
            let Ok(bmp) = CreateDIBSection(None, &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                return;
            };
            std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits.cast(), bgra.len());
            let _ = if live {
                DwmSetIconicLivePreviewBitmap(hwnd, bmp, None, 0)
            } else {
                DwmSetIconicThumbnail(hwnd, bmp, 0)
            };
            let _ = DeleteObject(bmp.into());
        }
    }

    pub fn update(win: &tauri::WebviewWindow, on: bool, playing: bool) {
        use tauri::Manager;
        let Ok(h) = win.hwnd() else { return };
        let hwnd = h.0 as isize;
        let app = win.app_handle().clone();
        let _ = APP.set(app.clone());
        let _ = win.run_on_main_thread(move || {
            ST.with_borrow_mut(|s| {
                (s.on, s.playing, s.app) = (on, playing, Some(app));
                label(s);
                if s.hwnd != hwnd {
                    // okno odbudowane z zasobnika ma nowy przycisk na pasku i trzeba go podpiąć od nowa
                    s.hwnd = hwnd;
                    s.added = false;
                    // SAFETY: run_on_main_thread daje wątek okna, czego wymaga SetWindowSubclass
                    unsafe {
                        let _ = SetWindowSubclass(HWND(hwnd as _), Some(on_msg), 0x5A, 0);
                    }
                }
                let _ = apply(s);
            })
        });
    }

    pub fn relabel(app: &tauri::AppHandle) {
        let _ = app.run_on_main_thread(|| {
            ST.with_borrow_mut(|s| {
                if s.hwnd != 0 {
                    label(s);
                    s.shown_paused = None;
                    let _ = apply(s);
                }
            })
        });
    }

    fn label(s: &mut State) {
        let t = crate::i18n::current();
        let keys = [
            "previousTrack",
            "play",
            "pause",
            "nextTrack",
            "taskbarPaused",
        ];
        s.tips = keys.map(|k| t.get(k).into());
        let tasks = ["trayPlayPause", "trayNext", "trayPrev"];
        let want = s.on.then(|| tasks.map(|k| t.get(k).to_string()));
        if s.jump.as_ref() != Some(&want) {
            if let Err(e) = jump_list(want.as_ref()) {
                crate::diag::warn(format!("[zenith] jump list: {e}"));
            }
            s.jump = Some(want);
        }
    }

    fn apply(s: &mut State) -> windows::core::Result<()> {
        if !s.added && !s.on {
            return Ok(());
        }
        let list = match &s.list {
            Some(l) => l.clone(),
            None => {
                // SAFETY: wątek okna z COM od tao; bez COM wywołanie zwraca błąd
                let l: ITaskbarList3 =
                    unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)? };
                // SAFETY: HrInit na świeżym obiekcie, przed każdą inną metodą listy
                unsafe { l.HrInit()? };
                s.list = Some(l.clone());
                l
            }
        };
        let icons = *s.icons.get_or_insert_with(make_icons);
        let b = buttons(s, &icons);
        let hwnd = HWND(s.hwnd as _);
        // dodanych przycisków nie da się usunąć, więc wyłączenie wtyczki tylko je ukrywa
        if s.added {
            // SAFETY: hwnd to okno tego procesu, a b ma te same identyfikatory co przy dodaniu
            unsafe { list.ThumbBarUpdateButtons(hwnd, &b)? };
        } else {
            // SAFETY: hwnd to okno tego procesu, lista po HrInit, b żyje przez całe wywołanie
            unsafe { list.ThumbBarAddButtons(hwnd, &b)? };
            s.added = true;
        }
        show_progress(s)
    }

    pub fn progress(win: &tauri::WebviewWindow, done: u64, total: u64) {
        let _ = win.run_on_main_thread(move || {
            ST.with_borrow_mut(|s| {
                s.progress = (done.min(total), total);
                let _ = show_progress(s);
            })
        });
    }

    fn show_progress(s: &mut State) -> windows::core::Result<()> {
        let Some(list) = s.list.clone() else {
            return Ok(());
        };
        let hwnd = HWND(s.hwnd as _);
        let (done, total) = s.progress;
        let paused = (s.on && total > 0).then_some(!s.playing);
        if paused != s.shown_paused {
            let state = match paused {
                None => TBPF_NOPROGRESS,
                Some(true) => TBPF_PAUSED,
                Some(false) => TBPF_NORMAL,
            };
            // SAFETY: hwnd to okno tego procesu, lista po HrInit
            unsafe { list.SetProgressState(hwnd, state)? };
            let badge = if paused == Some(true) {
                *s.badge.get_or_insert_with(make_badge)
            } else {
                HICON::default()
            };
            let tip = HSTRING::from(if badge.is_invalid() {
                ""
            } else {
                s.tips[4].as_str()
            });
            // SAFETY: badge to ikona z CreateIcon albo pusta (zdejmuje plakietkę), tip żyje przez wywołanie
            unsafe { list.SetOverlayIcon(hwnd, badge, &tip)? };
            s.shown_paused = paused;
        }
        if paused.is_some() {
            // SAFETY: hwnd to okno tego procesu, lista po HrInit
            unsafe { list.SetProgressValue(hwnd, done, total)? };
        }
        Ok(())
    }

    /// Zadania pod prawym przyciskiem ikony uruchamiają exe z flagą, a działająca kopia przejmuje ją jako akcję.
    fn jump_list(titles: Option<&[String; 3]>) -> windows::core::Result<()> {
        // SAFETY: wątek okna z COM od tao; bez COM wywołanie zwraca błąd
        let list: ICustomDestinationList =
            unsafe { CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)? };
        let Some(titles) = titles else {
            // SAFETY: pusty AppID oznacza listę bieżącego procesu
            return unsafe { list.DeleteList(PCWSTR::null()) };
        };
        let exe = std::env::current_exe().map_err(|e| {
            windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e.to_string())
        })?;
        let exe = HSTRING::from(exe.as_os_str());
        // SAFETY: wątek okna z COM od tao; bez COM wywołanie zwraca błąd
        let tasks: IObjectCollection =
            unsafe { CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)? };
        for (title, arg) in titles.iter().zip(["--toggle", "--next", "--prev"]) {
            // SAFETY: wątek okna z COM od tao; bez COM wywołanie zwraca błąd
            let link: IShellLinkW =
                unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)? };
            // SAFETY: vt zgadza się z pwszVal z SHStrDupW, a PropVariantClear zwalnia go raz po SetValue
            unsafe {
                link.SetPath(&exe)?;
                link.SetArguments(&HSTRING::from(arg))?;
                let mut pv = PROPVARIANT::default();
                let v = &mut *pv.Anonymous.Anonymous;
                v.vt = VT_LPWSTR;
                v.Anonymous.pwszVal = SHStrDupW(&HSTRING::from(title.as_str()))?;
                let store: IPropertyStore = link.cast()?;
                let set = store
                    .SetValue(&PKEY_Title, &pv)
                    .and_then(|_| store.Commit());
                let _ = PropVariantClear(&mut pv);
                set?;
                tasks.AddObject(&link)?;
            }
        }
        // SAFETY: kolejność BeginList, AddUserTasks, CommitList, której wymaga ICustomDestinationList
        unsafe {
            let mut slots = 0u32;
            let _removed: IObjectArray = list.BeginList(&mut slots)?;
            list.AddUserTasks(&tasks.cast::<IObjectArray>()?)?;
            list.CommitList()
        }
    }

    fn buttons(s: &State, icons: &[HICON; 4]) -> [THUMBBUTTON; 3] {
        let flags = if s.on { THBF_ENABLED } else { THBF_HIDDEN };
        let mid = if s.playing { 2 } else { 1 };
        [(0, 0), (1, mid), (2, 3)].map(|(slot, i)| {
            let mut b = THUMBBUTTON {
                dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                iId: ACTIONS[slot].0,
                hIcon: icons[i],
                dwFlags: flags,
                ..Default::default()
            };
            for (d, c) in b.szTip.iter_mut().zip(s.tips[i].encode_utf16().take(259)) {
                *d = c;
            }
            b
        })
    }

    unsafe extern "system" fn on_msg(
        hwnd: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        let live = msg == WM_DWMSENDICONICLIVEPREVIEWBITMAP;
        if (live || msg == WM_DWMSENDICONICTHUMBNAIL)
            && ICONIC.load(Ordering::SeqCst) == hwnd.0 as isize
        {
            send_cover(hwnd, live, lp);
            return LRESULT(0);
        }
        if msg == WM_COMMAND && (wp.0 >> 16) as u32 == THBN_CLICKED {
            let id = (wp.0 & 0xFFFF) as u32;
            if let Some(&(_, action)) = ACTIONS.iter().find(|(i, _)| *i == id) {
                // bez WebView akcję robi kolejka headless (listen_any w lib.rs), a jej nowy stan wraca tu
                // w tym samym wątku przez headless_playing, więc pożyczka ST musi być już oddana
                let app = ST.with(|c| c.try_borrow().ok().and_then(|s| s.app.clone()));
                if let Some(app) = app {
                    let _ = app.emit("zenith-mini-action", action);
                }
                return LRESULT(0);
            }
        }
        // Eksplorator po restarcie tworzy przycisk od nowa i przyciski trzeba dodać jeszcze raz
        static TASKBAR_CREATED: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
        // SAFETY: nazwa to literał w!, zakończony zerem
        let created = *TASKBAR_CREATED
            .get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) });
        if msg == created {
            ST.with(|c| {
                if let Ok(mut s) = c.try_borrow_mut() {
                    s.added = false;
                    let _ = apply(&mut s);
                }
            });
        }
        // okno główne ginie przy każdym zwolnieniu UI do zasobnika, a subclass trzeba zdjąć przed zniszczeniem
        if msg == WM_NCDESTROY {
            // SAFETY: wątek okna, ta sama procedura i id co przy SetWindowSubclass
            let _ = unsafe { RemoveWindowSubclass(hwnd, Some(on_msg), 0x5A) };
        }
        // SAFETY: argumenty przekazane bez zmian z tego samego wywołania procedury okna
        unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
    }

    // kolor ikon z motywu paska przy pierwszym użyciu; po zmianie motywu nowy dopiero po restarcie
    fn icon_px() -> usize {
        // SAFETY: sam odczyt metryki systemu, bez wskaźników
        unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 64) as usize
    }

    fn make_badge() -> HICON {
        let px = icon_px();
        let bgra = super::pause_badge(px);
        let mask = vec![0u8; px * px.div_ceil(16) * 2];
        // SAFETY: maska 1 bpp z wierszami do pełnego WORD i bgra px×px×4 bajtów pasują do px i 32 bpp
        unsafe {
            CreateIcon(
                None,
                px as i32,
                px as i32,
                1,
                32,
                mask.as_ptr(),
                bgra.as_ptr(),
            )
            .unwrap_or_default()
        }
    }

    fn make_icons() -> [HICON; 4] {
        let px = icon_px();
        let ink = if super::light_taskbar() { 0x20 } else { 0xFF };
        [0, 1, 2, 3].map(|g| {
            let alpha = super::raster(&super::glyph(g), px);
            let bgra: Vec<u8> = alpha.iter().flat_map(|&a| [ink, ink, ink, a]).collect();
            let mask = vec![0u8; px * px.div_ceil(16) * 2];
            // SAFETY: maska 1 bpp z wierszami do pełnego WORD i bgra px×px×4 bajtów pasują do px i 32 bpp
            unsafe {
                CreateIcon(
                    None,
                    px as i32,
                    px as i32,
                    1,
                    32,
                    mask.as_ptr(),
                    bgra.as_ptr(),
                )
                .unwrap_or_default()
            }
        })
    }
}

// okładka wpisana w w×h; z tłem (podgląd okna) leży na środku czarnego w×h, bez tła ma własny rozmiar
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn cover_bgra(jpeg: &[u8], w: u32, h: u32, pad: bool) -> Option<(u32, u32, Vec<u8>)> {
    let img = image::load_from_memory(jpeg).ok()?.to_rgb8();
    let k = (w as f32 / img.width() as f32).min(h as f32 / img.height() as f32);
    let aw = ((img.width() as f32 * k) as u32).clamp(1, w);
    let ah = ((img.height() as f32 * k) as u32).clamp(1, h);
    let art = image::imageops::resize(&img, aw, ah, image::imageops::FilterType::Triangle);
    let (cw, ch) = if pad { (w, h) } else { (aw, ah) };
    let (x0, y0) = ((cw - aw) / 2, (ch - ah) / 2);
    let mut out = vec![0u8; (cw * ch * 4) as usize];
    for (i, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i as u32 % cw, i as u32 / cw);
        let inside = (x0..x0 + aw).contains(&x) && (y0..y0 + ah).contains(&y);
        let [r, g, b] = if inside {
            art.get_pixel(x - x0, y - y0).0
        } else {
            [0; 3]
        };
        *px = [b, g, r, 255];
    }
    Some((cw, ch, out))
}

#[cfg(windows)]
fn light_taskbar() -> bool {
    crate::system_color::user_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "SystemUsesLightTheme",
    ) == Some(1)
}

type Poly = Vec<(f32, f32)>;

// 0 poprzedni, 1 odtwórz, 2 pauza, 3 następny; współrzędne w kwadracie 0..1
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn glyph(g: usize) -> Vec<Poly> {
    let rect = |x0: f32, x1: f32| vec![(x0, 0.2), (x1, 0.2), (x1, 0.8), (x0, 0.8)];
    let next = vec![vec![(0.18, 0.2), (0.62, 0.5), (0.18, 0.8)], rect(0.66, 0.8)];
    match g {
        0 => next
            .into_iter()
            .map(|p| p.into_iter().rev().map(|(x, y)| (1.0 - x, y)).collect())
            .collect(),
        1 => vec![vec![(0.26, 0.16), (0.84, 0.5), (0.26, 0.84)]],
        2 => vec![rect(0.24, 0.42), rect(0.58, 0.76)],
        _ => next,
    }
}

// plakietka na ikonie paska leży na kolorowym logo, więc ma własne ciemne koło pod białymi kreskami (BGRA)
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn pause_badge(px: usize) -> Vec<u8> {
    let disc: Poly = (0..32)
        .map(|i| {
            let a = i as f32 * std::f32::consts::TAU / 32.0;
            (0.5 + 0.5 * a.cos(), 0.5 + 0.5 * a.sin())
        })
        .collect();
    let bars: Vec<Poly> = glyph(2)
        .into_iter()
        .map(|p| {
            p.into_iter()
                .map(|(x, y)| (0.5 + (x - 0.5) * 0.6, 0.5 + (y - 0.5) * 0.6))
                .collect()
        })
        .collect();
    let (d, g) = (raster(&[disc], px), raster(&bars, px));
    d.iter()
        .zip(&g)
        .flat_map(|(&d, &g)| {
            let c = (0x20 + (0xFF - 0x20) * g as u32 / 255) as u8;
            [c, c, c, d]
        })
        .collect()
}

// pokrycie 4×4 próbki na piksel, żeby skosy trójkątów nie były poszarpane w 16 px
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn raster(polys: &[Poly], px: usize) -> Vec<u8> {
    let inside = |p: &Poly, x: f32, y: f32| {
        (0..p.len()).all(|i| {
            let ((ax, ay), (bx, by)) = (p[i], p[(i + 1) % p.len()]);
            (bx - ax) * (y - ay) - (by - ay) * (x - ax) >= 0.0
        })
    };
    let mut out = vec![0u8; px * px];
    for (i, a) in out.iter_mut().enumerate() {
        let (x, y) = ((i % px) as f32, (i / px) as f32);
        let mut hit = 0u32;
        for s in 0..16 {
            let u = (x + ((s % 4) as f32 + 0.5) / 4.0) / px as f32;
            let v = (y + ((s / 4) as f32 + 0.5) / 4.0) / px as f32;
            hit += polys.iter().any(|p| inside(p, u, v)) as u32;
        }
        *a = (hit * 255 / 16) as u8;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyphs_fill_their_shapes_and_leave_the_corners_clear() {
        for g in 0..4 {
            let a = raster(&glyph(g), 16);
            assert_eq!(a[0], 0, "glyph {g} corner");
            assert!(
                a.iter().filter(|&&v| v == 255).count() > 20,
                "glyph {g} is empty"
            );
        }
        // trójkąt odtwarzania stoi po lewej, a przycisk "poprzedni" to lustro "następnego"
        let play = raster(&glyph(1), 16);
        assert_eq!(play[8 * 16 + 5], 255);
        assert_eq!(play[8 * 16 + 14], 0);
        let (prev, next) = (raster(&glyph(0), 16), raster(&glyph(3), 16));
        for y in 0..16 {
            for x in 0..16 {
                assert_eq!(prev[y * 16 + x], next[y * 16 + 15 - x]);
            }
        }
    }

    #[test]
    fn pause_badge_is_a_dark_disc_with_white_bars() {
        let b = pause_badge(32);
        let at = |x: usize, y: usize| &b[(y * 32 + x) * 4..][..4];
        assert_eq!(at(0, 0)[3], 0, "corner stays clear");
        assert_eq!(at(16, 16), [0x20, 0x20, 0x20, 255], "gap between the bars");
        assert_eq!(at(12, 16), [255, 255, 255, 255], "left bar");
        assert_eq!(at(20, 16), [255, 255, 255, 255], "right bar");
    }

    #[test]
    fn cover_fits_the_box_and_the_preview_is_padded_black() {
        let img = image::RgbImage::from_pixel(40, 40, image::Rgb([200, 30, 30]));
        let mut jpeg = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(
                &mut std::io::Cursor::new(&mut jpeg),
                image::ImageFormat::Jpeg,
            )
            .unwrap();
        let (w, h, px) = cover_bgra(&jpeg, 100, 50, false).unwrap();
        assert_eq!((w, h, px.len()), (50, 50, 50 * 50 * 4));
        let (w, h, px) = cover_bgra(&jpeg, 100, 50, true).unwrap();
        assert_eq!((w, h), (100, 50));
        let at = |x: usize, y: usize| &px[(y * 100 + x) * 4..][..4];
        assert_eq!(at(5, 25), [0, 0, 0, 255]);
        let [b, _, r, a] = at(50, 25).try_into().unwrap();
        assert!(r > 150 && b < 80 && a == 255);
        assert!(cover_bgra(b"not an image", 10, 10, true).is_none());
    }
}
