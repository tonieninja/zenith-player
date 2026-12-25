//! Pasek zadań Windows: poprzedni, odtwórz i następny pod podglądem okna, postęp utworu i plakietka pauzy na ikonie,
//! te same polecenia pod prawym przyciskiem.
use crate::ui::AppWindow;
use std::cell::RefCell;
use std::sync::OnceLock;
use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Storage::EnhancedStorage::PKEY_Title;
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PROPVARIANT};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    DefSubclassProc, DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW,
    ITaskbarList3, SHStrDupW, SetWindowSubclass, ShellLink, TaskbarList, TBPF_NOPROGRESS, TBPF_NORMAL,
    TBPF_PAUSED, THBF_ENABLED, THBF_HIDDEN, THBN_CLICKED, THB_FLAGS, THB_ICON, THB_TOOLTIP, THUMBBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIcon, GetSystemMetrics, IsWindowVisible, RegisterWindowMessageW, HICON, SM_CXSMICON, WM_COMMAND,
};
use zenith_player_lib as zp;

const ACTIONS: [(u32, &str); 3] = [(0x5A00, "prev"), (0x5A01, "toggle-play"), (0x5A02, "next")];

#[derive(Default)]
struct State {
    hwnd: isize,
    list: Option<ITaskbarList3>,
    added: bool,
    // pasek działa jako administrator i odrzuca wszystko; bez tego odmowa szła do dziennika co sekundę
    refused: bool,
    on: bool,
    playing: bool,
    // poprzedni, odtwórz, pauza, następny, opis plakietki pauzy
    tips: [String; 5],
    icons: Option<[HICON; 4]>,
    // sekundy (zagrane, całość)
    progress: (u64, u64),
    badge: Option<HICON>,
    // to, co już widać jako pauzę: plakietka nie miga co sekundę
    shown_paused: Option<bool>,
    // None to lista jeszcze nie zsynchronizowana w tym procesie
    jump: Option<Option<[String; 3]>>,
}

thread_local! {
    // tylko wątek okna: tam przychodzą komunikaty i tam działa COM paska zadań
    static ST: RefCell<State> = RefCell::new(State::default());
}

/// Z zegara odtwarzacza; do systemu idzie tylko zmiana stanu albo pełnej sekundy.
pub fn tick(w: &AppWindow, playing: bool, t: f64, d: f64) {
    // zminimalizowane okno dalej ma przyciski pod podglądem, schowane do zasobnika już nie
    let shown = crate::chrome::hwnd_of(w).is_some_and(|h| {
        // SAFETY: uchwyt żywego okna, samo zapytanie o styl
        unsafe { IsWindowVisible(h) }.as_bool()
    });
    if !shown {
        return;
    }
    let on = crate::settings::plugin_on("taskbar-buttons");
    let total = if d.is_finite() && d > 0.0 { d.round() as u64 } else { 0 };
    let progress = ((t.max(0.0) as u64).min(total), total);
    ST.with_borrow_mut(|s| {
        if s.refused {
            return;
        }
        if s.hwnd == 0 {
            if !on {
                return;
            }
            let Some(h) = crate::chrome::hwnd_of(w) else { return };
            s.hwnd = h.0 as isize;
            // SAFETY: wątek okna, czego wymaga SetWindowSubclass; okno żyje do końca procesu
            unsafe {
                let _ = SetWindowSubclass(h, Some(on_msg), 0x5A, 0);
            }
        }
        let relabel = label(s, on);
        let changed = relabel || (s.on, s.playing) != (on, playing);
        if !changed && s.progress == progress {
            return;
        }
        (s.on, s.playing, s.progress) = (on, playing, progress);
        let done = if changed { apply(s) } else { show_progress(s) };
        if let Err(e) = done {
            s.refused = e.code() == windows::Win32::Foundation::E_ACCESSDENIED;
            zp::diag::debug(format!("[app] taskbar: {e}"));
        }
    });
}

/// Napisy po zmianie języka; true, gdy przyciski trzeba wysłać od nowa.
fn label(s: &mut State, on: bool) -> bool {
    let t = zp::i18n::current();
    let tips = ["previousTrack", "play", "pause", "nextTrack", "taskbarPaused"].map(|k| t.get(k));
    let same = s.tips.iter().zip(tips).all(|(a, b)| a == b);
    if !same {
        s.tips = tips.map(Into::into);
        s.shown_paused = None;
    }
    if !same || s.on != on || s.jump.is_none() {
        let tasks = ["trayPlayPause", "trayNext", "trayPrev"];
        let want = on.then(|| tasks.map(|k| t.get(k).to_string()));
        if s.jump.as_ref() != Some(&want) {
            s.jump = Some(want.clone());
            jump_list_later(want);
        }
    }
    !same
}

// zapis listy to kilkadziesiąt ms pracy powłoki na dysku, więc idzie poza wątkiem okna
fn jump_list_later(titles: Option<[String; 3]>) {
    std::thread::spawn(move || {
        if titles.as_ref().is_some_and(saved) {
            return;
        }
        // SAFETY: świeży wątek bez COM; CoUninitialize domyka udane CoInitializeEx, gdy obiekty listy już zwolniono
        let done = unsafe {
            let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let r = jump_list(titles.as_ref());
            if com.is_ok() {
                CoUninitialize();
            }
            r
        };
        if let Err(e) = done {
            zp::diag::warn(format!("[app] jump list: {e}"));
        }
    });
}

const ARGS: [&str; 3] = ["--toggle", "--next", "--prev"];

/// Lista zostaje w systemie po zamknięciu programu, a budowanie jej od nowa wczytuje kilkanaście bibliotek powłoki.
fn saved(titles: &[String; 3]) -> bool {
    let dir = std::env::var_os("APPDATA").map(std::path::PathBuf::from);
    let file = dir.map(|d| {
        d.join(r"Microsoft\Windows\Recent\CustomDestinations")
            .join(list_file(crate::engine::ID))
    });
    let bytes = file.and_then(|f| std::fs::read(f).ok()).unwrap_or_default();
    std::env::current_exe().is_ok_and(|e| e.to_str().is_some_and(|e| lists(&bytes, e, titles)))
}

/// Nazwa pliku listy: CRC-64 identyfikatora programu zapisanego wielkimi literami w UTF-16.
fn list_file(id: &str) -> String {
    let mut crc = !0u64;
    for b in id.to_uppercase().encode_utf16().flat_map(u16::to_le_bytes) {
        crc ^= b as u64;
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0x92C6_4265_D321_39A4 * (crc & 1));
        }
    }
    format!("{crc:x}.customDestinations-ms")
}

fn lists(file: &[u8], exe: &str, titles: &[String; 3]) -> bool {
    let has = |part: &[u8]| file.windows(part.len()).any(|w| w == part);
    let wide = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
    // skrót trzyma ścieżkę w stronie kodowej systemu, więc z innymi literami lista powstaje zawsze od nowa
    exe.is_ascii()
        && has(exe.as_bytes())
        && titles.iter().map(String::as_str).chain(ARGS).all(|s| !s.is_empty() && has(&wide(s)))
}

fn apply(s: &mut State) -> windows::core::Result<()> {
    if !s.added && !s.on {
        return Ok(());
    }
    let list = match &s.list {
        Some(l) => l.clone(),
        None => {
            // SAFETY: wątek okna z COM od winita; bez COM wywołanie zwraca błąd
            let l: ITaskbarList3 = unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)? };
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
    // SAFETY: COM włączony w tym wątku przez wołającego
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
    // SAFETY: COM włączony w tym wątku przez wołającego
    let tasks: IObjectCollection =
        unsafe { CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)? };
    for (title, arg) in titles.iter().zip(ARGS) {
        // SAFETY: COM włączony w tym wątku przez wołającego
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
    if msg == WM_COMMAND && (wp.0 >> 16) as u32 == THBN_CLICKED {
        let id = (wp.0 & 0xFFFF) as u32;
        if let Some(&(_, action)) = ACTIONS.iter().find(|(i, _)| *i == id) {
            // po powrocie z komunikatu, bo akcja od razu odświeża ten sam stan
            let _ = slint::invoke_from_event_loop(move || {
                zp::tray_action(action);
                crate::player::poke();
            });
            return LRESULT(0);
        }
    }
    // Eksplorator po restarcie i okno wracające z zasobnika tworzą przycisk od nowa, więc przyciski też
    static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();
    // SAFETY: nazwa to literał w!, zakończony zerem
    let created = *TASKBAR_CREATED
        .get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) });
    if msg == created {
        ST.with(|c| {
            if let Ok(mut s) = c.try_borrow_mut() {
                s.added = false;
                s.refused = false;
                s.shown_paused = None;
                let _ = apply(&mut s);
            }
        });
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
    let bgra = pause_badge(px);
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
    let ink = if zp::light_taskbar() { 0x20 } else { 0xFF };
    [0, 1, 2, 3].map(|g| {
        let alpha = raster(&glyph(g), px);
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

type Poly = Vec<(f32, f32)>;

// 0 poprzedni, 1 odtwórz, 2 pauza, 3 następny; współrzędne w kwadracie 0..1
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
    fn jump_list_is_rebuilt_only_when_the_saved_one_differs() {
        // nazwa pliku, którą Windows nadał liście zainstalowanego programu
        assert_eq!(list_file("com.zenithplayer.desktop"), "9ac2f78cb3456e1a.customDestinations-ms");
        let titles = ["Play / Pause", "Next track", "Previous track"].map(String::from);
        let mut file = br"C:\Zenith\zenith-player.exe".to_vec();
        for s in titles.iter().map(String::as_str).chain(ARGS) {
            file.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
        }
        assert!(lists(&file, r"C:\Zenith\zenith-player.exe", &titles));
        assert!(!lists(&file, r"D:\Zenith\zenith-player.exe", &titles), "moved program");
        let other = ["Odtwórz / Pauza", "Next track", "Previous track"].map(String::from);
        assert!(!lists(&file, r"C:\Zenith\zenith-player.exe", &other), "another language");
        assert!(!lists(&[], r"C:\Zenith\zenith-player.exe", &titles), "cleared by Windows");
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
}
