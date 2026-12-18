// Zrzut okna razem z warstwami kompozytora (PrintWindow z PW_RENDERFULLCONTENT), do porównań ze wzorcem.
#[cfg(windows)]
pub fn window(hwnd: windows::Win32::Foundation::HWND, path: &str) -> Result<(), String> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
    use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
    let mut r = RECT::default();
    // SAFETY: okno żyje przez cały zrzut, wywołanie na jego wątku
    unsafe { GetClientRect(hwnd, &mut r) }.map_err(|e| e.to_string())?;
    let (w, h) = (r.right, r.bottom);
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: DIB ma w·h pikseli 32-bitowych i czytamy dokładnie tyle; obiekty GDI zwalniane przed wyjściem
    let bgra = unsafe {
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            .map_err(|e| e.to_string())?;
        let old = SelectObject(dc, bmp.into());
        // 1 = obszar klienta, 2 = z treścią DirectComposition
        let ok = PrintWindow(hwnd, dc, PRINT_WINDOW_FLAGS(3)).as_bool();
        let px = std::slice::from_raw_parts(bits.cast::<u8>(), (w * h * 4) as usize).to_vec();
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        if !ok {
            return Err("PrintWindow failed".into());
        }
        px
    };
    let rgb: Vec<u8> = bgra
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0]])
        .collect();
    image::save_buffer(
        path,
        &rgb,
        w as u32,
        h as u32,
        image::ExtendedColorType::Rgb8,
    )
    .map_err(|e| e.to_string())
}
