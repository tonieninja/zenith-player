#![allow(clippy::undocumented_unsafe_blocks)]

#[cfg(target_os = "linux")]
pub fn tune(win: &tauri::WebviewWindow) {
    use webkit2gtk::{CacheModel, SettingsExt, WebContextExt, WebViewExt};
    if GPU_PROBE.swap(false, std::sync::atomic::Ordering::SeqCst) {
        if let Some((probe, _)) = render_marks() {
            let _ = std::fs::write(&probe, std::process::id().to_string());
            if let Ok(f) = std::fs::File::open(&probe) {
                use std::os::fd::AsRawFd;
                unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
                let _ = PROBE_LOCK.set(f);
            }
        }
    }
    let model = match std::env::var("ZENITH_WEBKIT_CACHE").as_deref() {
        Ok("browser") => CacheModel::WebBrowser,
        Ok("document") => CacheModel::DocumentBrowser,
        _ => CacheModel::DocumentViewer,
    };
    let app = tauri::Manager::app_handle(win).clone();
    let watch = win.label() == "main" && GPU_LEVEL.load(std::sync::atomic::Ordering::SeqCst) < 2;
    let _ = win.with_webview(move |wv| {
        let view = wv.inner();
        if let Some(ctx) = view.context() {
            ctx.set_cache_model(model);
        }
        if let Some(settings) = WebViewExt::settings(&view) {
            settings.set_enable_page_cache(false);
            settings.set_enable_webgl(false);
            settings.set_enable_back_forward_navigation_gestures(false);
            settings.set_javascript_can_access_clipboard(true);
            #[cfg(not(debug_assertions))]
            settings.set_enable_developer_extras(false);
        }
        if watch {
            use webkit2gtk::WebProcessTerminationReason as Why;
            let on_crash = app.clone();
            view.connect_web_process_terminated(move |_, why| {
                if matches!(why, Why::Crashed | Why::ExceededMemoryLimit) {
                    step_down_and_restart(&on_crash);
                }
            });
            view.connect_is_web_process_responsive_notify(move |v| {
                if v.is_web_process_responsive() {
                    return;
                }
                let (v, app) = (v.clone(), app.clone());
                let (mut cpu, mut tries) = (web_cpu(), 6);
                webkit2gtk::glib::timeout_add_seconds_local(10, move || {
                    use webkit2gtk::glib::ControlFlow::{Break, Continue};
                    let shown = tauri::Manager::get_webview_window(&app, "main")
                        .is_some_and(|w| w.is_visible().unwrap_or(false));
                    if !shown || v.is_web_process_responsive() || crate::windows::is_shutting_down()
                    {
                        return Break;
                    }
                    let now = web_cpu();
                    let busy = now
                        .iter()
                        .any(|(pid, s)| s.saturating_sub(*cpu.get(pid).unwrap_or(s)) >= 8);
                    cpu = now;
                    tries -= 1;
                    if busy && tries > 0 {
                        return Continue;
                    }
                    if busy {
                        app.request_restart();
                    } else {
                        step_down_and_restart(&app);
                    }
                    Break
                });
            });
        }
    });
}

#[cfg(target_os = "linux")]
fn web_cpu() -> std::collections::HashMap<u32, u64> {
    let me = std::process::id();
    let tick = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as u64;
    let of = |e: std::fs::DirEntry| {
        let pid = e.file_name().to_str()?.parse().ok()?;
        let stat = std::fs::read_to_string(e.path().join("stat")).ok()?;
        let (parent, ticks) = web_process_ticks(&stat)?;
        (parent == me).then_some((pid, ticks / tick))
    };
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(of)
        .collect()
}

#[cfg(any(target_os = "linux", test))]
fn web_process_ticks(stat: &str) -> Option<(u32, u64)> {
    let (name, rest) = stat.rsplit_once(')')?;
    name.split_once('(')?.1.strip_prefix("WebKitWeb")?;
    let f: Vec<&str> = rest.split_whitespace().collect();
    let num = |i: usize| f.get(i)?.parse::<u64>().ok();
    Some((num(1)? as u32, num(11)? + num(12)?))
}

#[cfg(target_os = "linux")]
fn step_down_and_restart(app: &tauri::AppHandle) {
    if crate::windows::is_shutting_down() {
        return;
    }
    if let Some((probe, _)) = render_marks() {
        let _ = std::fs::remove_file(&probe);
        let _ = std::fs::write(probe, "0");
    }
    app.request_restart();
}

#[cfg(windows)]
pub fn tune(win: &tauri::WebviewWindow) {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateIconFromResourceEx, GetSystemMetrics, LoadImageW, SendMessageW, ICON_BIG, ICON_SMALL,
        IMAGE_ICON, LR_DEFAULTCOLOR, LR_SHARED, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON,
        WM_SETICON,
    };
    let Ok(hwnd) = win.hwnd() else {
        return;
    };
    let icon = |cx, cy, own: Option<&[u8]>| unsafe {
        let (cx, cy) = (GetSystemMetrics(cx), GetSystemMetrics(cy));
        match own {
            Some(png) => CreateIconFromResourceEx(
                png.as_ptr(),
                png.len() as u32,
                1,
                0x0003_0000,
                cx,
                cy,
                LR_DEFAULTCOLOR,
            ),
            None => LoadImageW(
                GetModuleHandleW(std::ptr::null()),
                32512 as *const u16,
                IMAGE_ICON,
                cx,
                cy,
                LR_DEFAULTCOLOR | LR_SHARED,
            ),
        }
    };
    let pair = |own: Option<&[u8]>| {
        [
            icon(SM_CXSMICON, SM_CYSMICON, own) as isize,
            icon(SM_CXICON, SM_CYICON, own) as isize,
        ]
    };
    let icons = match crate::app_icon::custom() {
        None => pair(None),
        Some(png) => {
            static OWN: std::sync::Mutex<(Vec<u8>, [isize; 2])> =
                std::sync::Mutex::new((Vec::new(), [0; 2]));
            let mut own = OWN.lock().unwrap_or_else(|p| p.into_inner());
            if own.0 != png {
                *own = (png.clone(), pair(Some(&png)));
            }
            own.1
        }
    };
    for (kind, icon) in [ICON_SMALL, ICON_BIG].into_iter().zip(icons) {
        if icon != 0 {
            unsafe { SendMessageW(hwnd.0 as _, WM_SETICON, kind as usize, icon) };
        }
    }
}

#[cfg(target_os = "macos")]
pub fn tune(_win: &tauri::WebviewWindow) {}

#[cfg(target_os = "linux")]
pub fn early_init() {
    if std::env::var_os("MALLOC_ARENA_MAX").is_none() {
        std::env::set_var("MALLOC_ARENA_MAX", "2");
    }
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
        let mut lim: libc::rlimit = std::mem::zeroed();
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut lim) == 0 && lim.rlim_cur < lim.rlim_max {
            lim.rlim_cur = lim.rlim_max.min(65536);
            libc::setrlimit(libc::RLIMIT_NOFILE, &lim);
        }
    }
    software_rendering_defaults();
    if std::env::var_os("JSC_useJIT").is_none() && std::env::var("ZENITH_JIT").as_deref() == Ok("0")
    {
        std::env::set_var("JSC_useJIT", "0");
    }
    if std::env::var_os("GLIBC_TUNABLES").is_none() {
        std::env::set_var(
            "GLIBC_TUNABLES",
            "glibc.malloc.trim_threshold=131072:glibc.malloc.mmap_threshold=131072:glibc.malloc.arena_max=2",
        );
    }
    shadow_xdg_open();
    std::thread::Builder::new()
        .name("zenith-trim".into())
        .spawn(|| loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
            unsafe {
                libc::malloc_trim(0);
            }
        })
        .ok();
}

#[cfg(target_os = "linux")]
fn software_rendering_defaults() {
    if crate::safe_mode::on() {
        return set_default("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
    let nvidia = std::path::Path::new("/proc/driver/nvidia/version").exists();
    let force_dmabuf = || set_default("WEBKIT_FORCE_DMABUF_RENDERER", "1");
    if std::env::var("ZENITH_RENDER").as_deref() == Ok("gpu") {
        if nvidia {
            force_dmabuf();
        }
        return;
    }
    if nvidia {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            set_default("__NV_DISABLE_EXPLICIT_SYNC", "1");
        }
        set_default("WEBKIT_DISABLE_DMABUF_ATLAS", "1");
        let level = gpu_render_level();
        GPU_LEVEL.store(level, std::sync::atomic::Ordering::SeqCst);
        match level {
            0 => {
                force_dmabuf();
                GPU_PROBE.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            1 if nvidia_drives_display() => {
                force_dmabuf();
                set_default("WEBKIT_DMABUF_RENDERER_FORCE_SHM", "1");
                GPU_PROBE.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            _ => {
                GPU_LEVEL.store(2, std::sync::atomic::Ordering::SeqCst);
                set_default("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
            }
        }
        return;
    }
    if has_render_node() {
        return;
    }
    set_default("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
}

#[cfg(target_os = "linux")]
static GPU_PROBE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn probing() -> bool {
    #[cfg(target_os = "linux")]
    return GPU_PROBE.load(std::sync::atomic::Ordering::SeqCst);
    #[cfg(not(target_os = "linux"))]
    false
}

#[cfg(target_os = "linux")]
static PROBE_LOCK: std::sync::OnceLock<std::fs::File> = std::sync::OnceLock::new();

#[cfg(target_os = "linux")]
static GPU_LEVEL: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);

#[cfg(target_os = "linux")]
fn nvidia_drives_display() -> bool {
    std::fs::read_dir("/sys/class/drm").map_or(true, |d| {
        let read = |p: std::path::PathBuf| std::fs::read_to_string(p).unwrap_or_default();
        let boot: Vec<_> = d
            .flatten()
            .map(|e| e.path().join("device"))
            .filter(|dev| read(dev.join("boot_vga")).trim() == "1")
            .collect();
        boot.is_empty()
            || boot
                .iter()
                .any(|dev| read(dev.join("vendor")).trim() == "0x10de")
    })
}

#[cfg(target_os = "linux")]
fn render_marks() -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    use std::path::PathBuf;
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    let dir = base.join("com.zenithplayer.desktop");
    let tag = if std::env::var_os("APPIMAGE").is_some() {
        "-appimage"
    } else {
        ""
    };
    Some((
        dir.join(format!("render-probe{tag}")),
        dir.join(format!("render-safe{tag}")),
    ))
}

#[cfg(target_os = "linux")]
fn gpu_render_level() -> u8 {
    render_marks().map_or(2, |(probe, safe)| {
        if let Some(dir) = probe.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        render_level_at(&probe, &safe, env!("CARGO_PKG_VERSION"), || {
            use std::os::fd::AsRawFd;
            std::fs::File::open(&probe).is_ok_and(|f| unsafe {
                libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) != 0
            })
        })
    })
}

#[cfg(target_os = "linux")]
fn render_level_at(
    probe: &std::path::Path,
    safe: &std::path::Path,
    version: &str,
    alive: impl Fn() -> bool,
) -> u8 {
    let cpu = format!("{version} cpu");
    let level = match std::fs::read_to_string(safe) {
        Ok(v) if v == cpu => return 2,
        Ok(v) if v == version => 1,
        _ => 0,
    };
    if !probe.exists() || alive() {
        return level;
    }
    let _ = std::fs::remove_file(probe);
    let _ = std::fs::write(safe, if level == 0 { version } else { cpu.as_str() });
    level + 1
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn each_failed_gpu_start_steps_down_one_level_until_the_next_version() {
        let dir = std::env::temp_dir().join(format!("zenith-render-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (probe, safe) = (dir.join("render-probe"), dir.join("render-safe"));
        let dead = || false;
        let level = |v| super::render_level_at(&probe, &safe, v, dead);
        assert_eq!(level("1.0.0"), 0);
        std::fs::write(&probe, "4242").unwrap();
        assert_eq!(super::render_level_at(&probe, &safe, "1.0.0", || true), 0);
        assert!(probe.exists());
        assert_eq!(level("1.0.0"), 1);
        assert!(!probe.exists());
        assert_eq!(level("1.0.0"), 1);
        std::fs::write(&probe, "4242").unwrap();
        assert_eq!(level("1.0.0"), 2);
        assert_eq!(level("1.0.0"), 2);
        assert_eq!(level("1.0.1"), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

pub fn clear_gpu_probe() {
    #[cfg(target_os = "linux")]
    if let Some((probe, _)) = render_marks() {
        let _ = std::fs::remove_file(probe);
    }
}

pub fn gpu_render_ok() {
    #[cfg(target_os = "linux")]
    if let Some((probe, _)) = render_marks().filter(|(p, _)| p.exists()) {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(5));
            let _ = std::fs::remove_file(probe);
        });
    }
}

#[cfg(target_os = "linux")]
fn shadow_xdg_open() {
    use std::os::unix::fs::PermissionsExt;
    if std::env::var_os("APPIMAGE").is_some() || std::env::var_os("FLATPAK_ID").is_some() {
        return;
    }
    let Some(run) = std::env::var_os("XDG_RUNTIME_DIR") else {
        return;
    };
    let dir = std::path::Path::new(&run).join("zenith-bin");
    let file = dir.join("xdg-open");
    let written = std::fs::create_dir_all(&dir)
        .and_then(|_| std::fs::write(&file, include_str!("../linux/xdg-open")))
        .and_then(|_| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)));
    if written.is_err() {
        return;
    }
    let old = std::env::var_os("PATH").unwrap_or_default();
    let paths = std::iter::once(dir).chain(std::env::split_paths(&old));
    if let Ok(path) = std::env::join_paths(paths) {
        std::env::set_var("PATH", path);
    }
}

#[cfg(target_os = "linux")]
fn set_default(key: &str, value: &str) {
    if std::env::var_os(key).is_none() {
        std::env::set_var(key, value);
    }
}

#[cfg(target_os = "linux")]
fn has_render_node() -> bool {
    std::fs::read_dir("/dev/dri")
        .map(|d| {
            d.flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with("renderD"))
        })
        .unwrap_or(false)
}

#[cfg(not(target_os = "linux"))]
pub fn early_init() {}

#[cfg(test)]
mod cpu_tests {
    #[test]
    fn only_web_processes_are_counted() {
        let rest = ") R 4242 1 1 0 -1 4194304 9 0 0 0 750 50 3 4 20 0 9 0 100";
        let ticks = |name: &str| super::web_process_ticks(&format!("77 ({name}{rest}"));
        assert_eq!(ticks("WebKitWebProces"), Some((4242, 800)));
        assert_eq!(ticks("WebKitNetworkPr"), None);
        assert_eq!(super::web_process_ticks(""), None);
    }
}
