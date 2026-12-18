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
use zenith::layers::windows::{Compositor, Step};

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
        let view = comp.viewport(420.0, 40.0, vw as f32, vh as f32)?;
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
        let layer = comp.layer(hwnd, &view, &px, vw, LINE * LINES)?;
        drop(px);
        let steps: Vec<Step> = (1..LINES)
            .map(|i| Step {
                at: 2.0 * i as f64,
                secs: 0.3,
                from: -(LINE * (i - 1)) as f32,
                to: -(LINE * i) as f32,
                ease: true,
            })
            .collect();
        layer.scroll(&comp.motion(&steps)?)?;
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
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
    let Ok(dir) = std::env::var("SHOT") else {
        return;
    };
    // SAFETY: DIB w·h 32-bit, czytamy dokładnie tyle bajtów; obiekty GDI zwalniane przed wyjściem
    unsafe {
        let _ = KillTimer(Some(hwnd), id);
        let mut r = RECT::default();
        let _ = GetClientRect(hwnd, &mut r);
        let (w, h) = (r.right, r.bottom);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: 40,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            return;
        };
        let old = SelectObject(dc, bmp.into());
        // 1 = tylko obszar klienta, 2 = z treścią DirectComposition
        let _ = PrintWindow(hwnd, dc, PRINT_WINDOW_FLAGS(3));
        let px = std::slice::from_raw_parts(bits.cast::<u8>(), (w * h * 4) as usize);
        let mut f = Vec::with_capacity(54 + px.len());
        f.extend_from_slice(b"BM");
        f.extend_from_slice(&((54 + px.len()) as u32).to_le_bytes());
        f.extend_from_slice(&[0; 4]);
        f.extend_from_slice(&54u32.to_le_bytes());
        f.extend_from_slice(&40u32.to_le_bytes());
        f.extend_from_slice(&w.to_le_bytes());
        f.extend_from_slice(&(-h).to_le_bytes());
        f.extend_from_slice(&1u16.to_le_bytes());
        f.extend_from_slice(&32u16.to_le_bytes());
        f.extend_from_slice(&[0; 24]);
        f.extend_from_slice(px);
        let _ = std::fs::write(format!("{dir}/shot-{id}.bmp"), f);
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
    }
}
