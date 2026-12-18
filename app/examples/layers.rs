// Pomiar warstw: 60 wierszy przewijanych przez kompozytor co 2 s, proces śpi. SIZE=1920x1080 SECONDS=30
// SHOT=katalog SHOTS=2.9,3.6: zrzuty z treścią kompozytora (PrintWindow z PW_RENDERFULLCONTENT)
#![windows_subsystem = "windows"]
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, EndPaint, FillRect, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use zenith::layers::motion::{Ease, Step};
use zenith::layers::windows::Compositor;

const LINE: i32 = 80;
const LINES: i32 = 60;

extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: standardowa procedura okna wołana przez system na wątku okna
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                FillRect(
                    dc,
                    &ps.rcPaint,
                    CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x1f1614)),
                );
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_TIMER if wp.0 >= 2 => {
                shot(hwnd, wp.0);
                LRESULT(0)
            }
            WM_TIMER | WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

fn main() -> windows::core::Result<()> {
    let (w, h) = std::env::var("SIZE")
        .ok()
        .and_then(|s| {
            s.split_once('x')
                .and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))
        })
        .unwrap_or((1280, 800));
    let secs: u32 = std::env::var("SECONDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(30);
    // SAFETY: rejestracja klasy i okno na wątku głównym, pętla komunikatów poniżej
    unsafe {
        let inst = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: inst.into(),
            lpszClassName: w!("zenith-layers"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            Default::default(),
            w!("zenith-layers"),
            w!("Zenith layers"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            0,
            0,
            w,
            h,
            None,
            None,
            Some(inst.into()),
            None,
        )?;
        let comp = Compositor::new(hwnd)?;
        let (vw, vh) = (w - 460, h - 120);
        let view = comp.group(None)?;
        view.place(420.0, 40.0)?;
        comp.clip(&view, 0.0, 0.0, vw as f32, vh as f32)?;
        // wiersz = pasek z półprzezroczystą bielą (premultiplied), co drugi jaśniejszy
        let mut px = vec![0u32; (vw * LINE * LINES) as usize];
        for y in 0..LINE * LINES {
            let in_line = y % LINE;
            if !(20..56).contains(&in_line) {
                continue;
            }
            let a: u32 = if (y / LINE) % 2 == 0 { 0xe0 } else { 0x70 };
            let len = vw * (5 + (y / LINE * 7) % 5) / 10;
            for x in 0..len {
                px[(y * vw + x) as usize] = a << 24 | a << 16 | a << 8 | a;
            }
        }
        let layer = comp.layer(hwnd, Some(&view), &px, vw, LINE * LINES)?;
        drop(px);
        let steps: Vec<Step> = (1..LINES)
            .map(|i| Step {
                at: 2.0 * i as f64,
                secs: 0.3,
                from: -(LINE * (i - 1)) as f32,
                to: -(LINE * i) as f32,
                ease: Ease::Css(0.0, 0.0, 0.58, 1.0),
            })
            .collect();
        layer.move_y(&comp.motion(&steps)?)?;
        comp.commit()?;
        SetTimer(Some(hwnd), 1, secs * 1000, None);
        for (i, at) in std::env::var("SHOTS")
            .unwrap_or_default()
            .split(',')
            .filter_map(|t| t.parse::<f64>().ok())
            .enumerate()
        {
            SetTimer(Some(hwnd), i + 2, (at * 1000.0) as u32, None);
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

fn shot(hwnd: HWND, id: usize) {
    if let Ok(dir) = std::env::var("SHOT") {
        // SAFETY: zegar należy do tego okna
        let _ = unsafe { KillTimer(Some(hwnd), id) };
        let _ = zenith::shot::window(hwnd, &format!("{dir}/shot-{id}.png"));
    }
}
