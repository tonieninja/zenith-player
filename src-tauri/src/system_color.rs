//! Kolor z tapety: z plików, które zostawiają pywal, wallust i matugen, a bez nich akcent systemu.

use serde_json::Value;
use std::path::PathBuf;

/// `async`, bo na Linuksie pyta portal pulpitu, a na macOS uruchamia `defaults`.
pub fn system_accent() -> Option<String> {
    // plik z szablonu matugena albo wallusta wygrywa, bo ktoś zrobił go właśnie dla Zenitha
    let own = crate::host::config_dir()
        .ok()
        .map(|d| d.join("colors.json"));
    let wal = ::dirs::home_dir().map(|h| {
        std::env::var_os("XDG_CACHE_HOME")
            .map_or_else(|| h.join(".cache"), PathBuf::from)
            .join("wal")
            .join("colors.json")
    });
    [own, wal]
        .into_iter()
        .flatten()
        .filter_map(|p| serde_json::from_slice(&std::fs::read(p).ok()?).ok())
        .find_map(|v| accent_in(&v))
        .or_else(os_accent)
}

fn hex(v: &Value) -> Option<String> {
    let s = v.as_str()?.trim();
    let digits = s.strip_prefix('#')?;
    (digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| s.to_ascii_lowercase())
}

/// `{"accent": "#rrggbb"}` albo plik pywala, w którym akcentem jest najbardziej nasycony z kolorów 1–6.
fn accent_in(v: &Value) -> Option<String> {
    hex(&v["accent"]).or_else(|| {
        (1..=6)
            .filter_map(|i| hex(&v["colors"][format!("color{i}")]))
            .max_by_key(|c| {
                let part = |i: usize| u8::from_str_radix(&c[i..i + 2], 16).unwrap_or(0);
                let rgb = [part(1), part(3), part(5)];
                rgb.iter().max().unwrap_or(&0) - rgb.iter().min().unwrap_or(&0)
            })
    })
}

#[cfg(windows)]
pub fn light_taskbar() -> bool {
    user_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "SystemUsesLightTheme",
    ) == Some(1)
}

#[cfg(windows)]
pub fn user_dword(key: &str, name: &str) -> Option<u32> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, name) = (wide(key), wide(name));
    let (mut v, mut n) = (0u32, 4u32);
    // SAFETY: key i name kończą się zerem, a n podaje dokładnie 4 bajty v
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut v as *mut u32).cast(),
            &mut n,
        )
    };
    (r == 0).then_some(v)
}

/// Rozmiar tekstu w procentach i wysoki kontrast z ustawień dostępności Windows.
#[cfg(windows)]
pub fn sight() -> (u32, bool) {
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETHIGHCONTRAST};
    let text = user_dword(r"Software\Microsoft\Accessibility", "TextScaleFactor").unwrap_or(100);
    let mut hc = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let (size, at) = (hc.cbSize, (&raw mut hc).cast());
    // SAFETY: size to rozmiar hc, a hc żyje do końca wywołania
    let ok =
        unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, size, Some(at), Default::default()) };
    (text, ok.is_ok() && hc.dwFlags.contains(HCF_HIGHCONTRASTON))
}

#[cfg(windows)]
fn os_accent() -> Option<String> {
    // bajty idą od czerwieni, czyli w liczbie od końca: 0xAABBGGRR
    let [r, g, b, _] = user_dword(r"Software\Microsoft\Windows\DWM", "AccentColor")?.to_le_bytes();
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

#[cfg(target_os = "linux")]
fn os_accent() -> Option<String> {
    let conn = zbus::blocking::Connection::session().ok()?;
    let reply = conn
        .call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.Settings"),
            "ReadOne",
            &("org.freedesktop.appearance", "accent-color"),
        )
        .ok()?;
    let value: zbus::zvariant::OwnedValue = reply.body().deserialize().ok()?;
    let (r, g, b): (f64, f64, f64) = value.try_into().ok()?;
    // wartości poza zakresem znaczą w portalu „nie ustawiono”
    [r, g, b].iter().all(|c| (0.0..=1.0).contains(c)).then(|| {
        let byte = |c: f64| (c * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b))
    })
}

#[cfg(target_os = "macos")]
fn os_accent() -> Option<String> {
    let out = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleAccentColor"])
        .output()
        .ok()?;
    // bez wybranego koloru klucza nie ma, a macOS pokazuje wtedy niebieski
    let picked = String::from_utf8_lossy(&out.stdout).trim().parse::<i8>();
    Some(
        match picked {
            Ok(-1) => "#8c8c8c",
            Ok(0) => "#ff5257",
            Ok(1) => "#f7821b",
            Ok(2) => "#ffc600",
            Ok(3) => "#62ba46",
            Ok(5) => "#a550a7",
            Ok(6) => "#f74f9e",
            _ => "#007aff",
        }
        .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::accent_in;
    use serde_json::json;

    #[test]
    fn takes_the_accent_or_the_strongest_pywal_color() {
        assert_eq!(
            accent_in(&json!({ "accent": "#AABBCC" })).as_deref(),
            Some("#aabbcc")
        );
        let wal = json!({ "colors": {
            "color0": "#ff0000", "color1": "#503c3c", "color4": "#3366cc", "color5": "nope"
        }});
        assert_eq!(accent_in(&wal).as_deref(), Some("#3366cc"));
        for bad in [json!({}), json!({ "accent": "red" }), json!([1])] {
            assert_eq!(accent_in(&bad), None);
        }
    }
}
