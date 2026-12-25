use crate::diag::{self, Entry};
use crate::updater::{kind, Kind};
use serde::Serialize;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const FILE: &str = "zenith.log";
const OLD: &str = "zenith.old.log";
const MAX_BYTES: u64 = 1024 * 1024;
// tyle poprzednich uruchomień wraca do panelu; reszta bufora zostaje na bieżące
const RESTORED: usize = 300;
const MAX_CRASHES: usize = 5;
const MAX_CRASH_CHARS: usize = 4000;
const CLOSED: &str = "[zenith] closed";
const CLOSING: &str = "[zenith] closing";
pub(crate) const PANIC: &str = "[panic]";
pub(crate) const UI_CRASH: &str = "[ui crash]";

struct Disk {
    dir: PathBuf,
    file: File,
    len: u64,
}

static DISK: Mutex<Option<Disk>> = Mutex::new(None);

impl Disk {
    fn open(dir: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let file = File::options()
            .create(true)
            .append(true)
            .open(dir.join(FILE))?;
        let len = file.metadata()?.len();
        Ok(Self {
            dir: dir.to_path_buf(),
            file,
            len,
        })
    }

    fn write(&mut self, e: &Entry) -> io::Result<()> {
        let mut line = serde_json::to_vec(e)?;
        line.push(b'\n');
        if self.len > 0 && self.len + line.len() as u64 > MAX_BYTES {
            std::fs::rename(self.dir.join(FILE), self.dir.join(OLD))?;
            *self = Self::open(&self.dir)?;
        }
        self.len += line.len() as u64;
        self.file.write_all(&line)
    }
}

pub(crate) fn read(dir: &Path) -> Vec<Entry> {
    last(dir, usize::MAX)
}

/// Ostatnie `n` wpisów od najstarszego; pełne pliki mają 2 MB, a start potrzebuje z nich trzystu linii.
fn last(dir: &Path, n: usize) -> Vec<Entry> {
    let files = [FILE, OLD].map(|f| std::fs::read(dir.join(f)).unwrap_or_default());
    // zanik prądu urywa ostatnią linię w połowie
    let lines = files.iter().flat_map(|b| b.rsplit(|&c| c == b'\n'));
    let mut all: Vec<Entry> = lines
        .filter_map(|l| serde_json::from_slice(l).ok())
        .take(n)
        .collect();
    all.reverse();
    all
}

fn disk() -> std::sync::MutexGuard<'static, Option<Disk>> {
    DISK.lock().unwrap_or_else(|p| p.into_inner())
}

/// Zapis od razu, bez bufora: po awarii liczą się właśnie ostatnie linie.
pub fn write(e: &Entry) {
    // wpisy niosą ID utworów, a prywatna sesja nie zostawia po sobie śladu na dysku
    if crate::native_audio::is_private() {
        return;
    }
    if let Some(d) = disk().as_mut() {
        let _ = d.write(e);
    }
}

/// Zwraca, czy poprzednie uruchomienie zamknęło się zwyczajnie.
pub fn init(dir: &Path) -> bool {
    let before = last(dir, RESTORED);
    let last = before.last().map(|e| e.msg().to_string());
    let early = diag::restore(before);
    match Disk::open(dir) {
        Ok(mut d) => {
            // urwana linia bez końca wiersza skleiłaby się z pierwszą nową
            let _ = d.file.write_all(b"\n");
            *disk() = Some(d);
        }
        Err(e) => diag::warn(format!("[zenith] no log file: {e}")),
    }
    early.iter().for_each(write);
    match last.as_deref() {
        Some(CLOSED) | None => {}
        Some(CLOSING) => diag::warn(
            "[zenith] the previous run was stopped while closing (system shutdown or a slow exit)"
                .into(),
        ),
        Some(_) => diag::warn(
            "[zenith] the previous run ended without closing (crash, kill, update)".into(),
        ),
    }
    let safe = if crate::safe_mode::on() {
        " in safe mode"
    } else {
        ""
    };
    diag::log(format!(
        "[zenith] started {}{safe}",
        env!("CARGO_PKG_VERSION")
    ));
    last.as_deref() == Some(CLOSED)
}

/// Odróżnia proces ubity w trakcie zamykania, np. przez wyłączany system, od awarii w trakcie pracy.
pub fn closing() {
    if let Some(d) = disk().as_mut() {
        let _ = d.write(&Entry::info(CLOSING));
    }
}

pub fn close() {
    let mut g = disk();
    if let Some(d) = g.as_mut() {
        let _ = d.write(&Entry::info(CLOSED));
    }
    // wątki kończące po zamknięciu nie mogą dopisać się za znacznikiem
    *g = None;
}

pub fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // domyślny opis idzie na stderr bez anonimizacji, a na Linuksie stamtąd do journald
        if std::env::var_os("RUST_BACKTRACE").is_some() {
            default(info);
        }
        let thread = std::thread::current();
        let text = format!("{PANIC} {}: {info}", thread.name().unwrap_or("?"));
        diag::error(text.chars().take(MAX_CRASH_CHARS).collect());
    }));
}

fn crashes(all: Vec<Entry>) -> Vec<Entry> {
    let mut hits: Vec<Entry> = all
        .into_iter()
        .filter(|e| {
            [PANIC, UI_CRASH, crate::crash::CRASH, crate::crash::HANG]
                .iter()
                .any(|p| e.msg().starts_with(p))
        })
        .collect();
    hits.split_off(hits.len().saturating_sub(MAX_CRASHES))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    version: &'static str,
    system: String,
    desktop: Option<String>,
    // dokładne brzmienie opcji z .github/ISSUE_TEMPLATE/bug.yml; inne GitHub pomija przy wypełnianiu
    form_os: &'static str,
    form_install: &'static str,
    crashes: Vec<Entry>,
}

fn system_info() -> SystemInfo {
    let flatpak = std::env::var_os("FLATPAK_ID").is_some();
    let dir = disk().as_ref().map(|d| d.dir.clone());
    SystemInfo {
        version: env!("CARGO_PKG_VERSION"),
        system: format!("{} {}", os_name(), std::env::consts::ARCH),
        desktop: desktop(),
        form_os: form_os(flatpak),
        form_install: form_install(flatpak),
        crashes: dir.map(|d| crashes(read(&d))).unwrap_or_default(),
    }
}

#[cfg(windows)]
fn win_build() -> u32 {
    crate::desktop::build()
}
#[cfg(not(windows))]
fn win_build() -> u32 {
    0
}

fn form_os(flatpak: bool) -> &'static str {
    let arch = std::env::consts::ARCH;
    if cfg!(target_os = "macos") {
        return if arch == "aarch64" {
            "macOS (Apple Silicon)"
        } else {
            "macOS (Intel)"
        };
    }
    if cfg!(windows) {
        return match arch {
            "aarch64" => "Windows on ARM",
            "x86" => "Windows, 32-bit build",
            _ if win_build() >= 22000 => "Windows 11",
            _ => "Windows 10",
        };
    }
    match kind() {
        _ if flatpak => "Linux (Flatpak)",
        Kind::Deb => "Linux (deb)",
        Kind::Rpm => "Linux (rpm)",
        Kind::AppImage => "Linux (AppImage)",
        _ => "Linux (AUR, Nix, tar.gz or your own build)",
    }
}

fn form_install(flatpak: bool) -> &'static str {
    if std::env::current_exe().is_ok_and(|exe| crate::updater::under_scoop(&exe)) {
        return "Scoop";
    }
    match kind() {
        Kind::Nsis | Kind::Msi => "Windows installer (setup.exe or msi)",
        Kind::Mac => "macOS (.dmg)",
        Kind::Deb | Kind::Rpm | Kind::AppImage => "A Linux package",
        _ if flatpak || crate::repackaged_deb() => "A Linux package",
        _ if crate::updater::is_portable() => "Portable exe",
        _ => "Built it myself",
    }
}

#[cfg(windows)]
pub(crate) fn os_name() -> String {
    let build = win_build();
    let name = if build >= 22000 { 11 } else { 10 };
    format!("Windows {name} (build {build})")
}

#[cfg(target_os = "macos")]
pub(crate) fn os_name() -> String {
    let v = std::process::Command::new("sw_vers")
        .arg("-productVersion")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    format!("macOS {v}")
}

#[cfg(target_os = "linux")]
pub(crate) fn os_name() -> String {
    // w piaskownicy Flatpaka /etc/os-release opisuje runtime, a nie system użytkownika
    ["/run/host/os-release", "/etc/os-release"]
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .find_map(|s| pretty_name(&s))
        .unwrap_or_else(|| "Linux".into())
}

#[cfg(any(target_os = "linux", test))]
fn pretty_name(os_release: &str) -> Option<String> {
    os_release
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .map(|v| v.trim_matches('"').to_string())
}

fn desktop() -> Option<String> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let nvidia = Path::new("/proc/driver/nvidia/version").exists();
    let parts = [
        std::env::var("XDG_CURRENT_DESKTOP").ok(),
        std::env::var("XDG_SESSION_TYPE").ok(),
        nvidia.then(|| "NVIDIA".into()),
    ];
    Some(parts.into_iter().flatten().collect::<Vec<_>>().join(", "))
}

/// GitHub odrzuca treść zgłoszenia powyżej 65536 znaków, a reszta pól też musi się zmieścić.
const MAX_REPORT: usize = 55_000;

fn rank(l: diag::Level) -> u8 {
    l as u8
}

/// Data i godzina lokalna, poziom na 5 znakach, treść.
fn log_line(e: &Entry, offset: i64) -> String {
    let at = time::OffsetDateTime::from_unix_timestamp(e.t as i64 + offset)
        .unwrap_or(time::OffsetDateTime::UNIX_EPOCH);
    let level = format!("{:?}", e.level).to_uppercase();
    format!(
        "{}-{:02}-{:02} {:02}:{:02}:{:02} {level:<5} {}",
        at.year(),
        at.month() as u8,
        at.day(),
        at.hour(),
        at.minute(),
        at.second(),
        e.msg
    )
}

/// Ostatnie wpisy od poziomu `min` w górę (próg, jak filtr listy), sformatowane do pokazania.
pub fn native_logs(min: diag::Level, limit: usize) -> Vec<(diag::Level, String)> {
    let offset = crate::library::local_offset().unwrap_or(0);
    let all = diag::diag_logs(None);
    let shown: Vec<_> = all.iter().filter(|e| rank(e.level) <= rank(min)).collect();
    let skip = shown.len().saturating_sub(limit);
    shown[skip..]
        .iter()
        .map(|e| (e.level, log_line(e, offset)))
        .collect()
}

/// Raport do schowka; przy przycinaniu zostają najnowsze wpisy.
pub fn native_text(min: diag::Level) -> String {
    let info = system_info();
    let offset = crate::library::local_offset().unwrap_or(0);
    let plugins = crate::prefs::value("zenith_plugins_enabled")
        .and_then(|s| serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&s).ok())
        .map(|m| {
            let on: Vec<_> = m
                .iter()
                .filter(|(_, v)| v.as_bool() == Some(true))
                .map(|(k, _)| k.as_str())
                .collect();
            if on.is_empty() {
                "none".to_string()
            } else {
                on.join(", ")
            }
        })
        .unwrap_or_else(|| "none".into());
    let desktop = info
        .desktop
        .as_ref()
        .map(|d| format!(" · {d}"))
        .unwrap_or_default();
    let crashes = if info.crashes.is_empty() {
        "none".to_string()
    } else {
        info.crashes.len().to_string()
    };
    let mut head = vec![
        format!(
            "Zenith {} · {} · {} · Slint{desktop}",
            info.version, info.system, info.form_install
        ),
        format!("Plugins: {plugins}"),
        format!("YouTube refusals: {}", diag::refusals()),
        String::new(),
        format!("Crashes: {crashes}"),
    ];
    head.extend(info.crashes.iter().map(|e| log_line(e, offset)));
    head.extend([String::new(), "Log:".into()]);
    let head = head.join("\n");
    let mut left = MAX_REPORT.saturating_sub(head.len());
    let mut lines = Vec::new();
    for e in diag::diag_logs(None)
        .iter()
        .rev()
        .filter(|e| rank(e.level) <= rank(min))
    {
        let line = log_line(e, offset);
        if line.len() + 1 > left {
            break;
        }
        left -= line.len() + 1;
        lines.push(line);
    }
    lines.reverse();
    std::iter::once(head)
        .chain(lines)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Formularz błędu na GitHubie z wypełnioną wersją, systemem i rodzajem instalacji.
pub fn bug_url() -> String {
    let info = system_info();
    let mut q = vec![
        ("template", "bug.yml".to_string()),
        ("version", info.version.to_string()),
        ("os", info.form_os.to_string()),
        ("install", info.form_install.to_string()),
    ];
    if let Some(d) = &info.desktop {
        q.push(("desktop", format!("{}, {d}", info.system)));
    }
    url::Url::parse_with_params("https://github.com/tonieninja/zenith-player/issues/new", q)
        .map(String::from)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_line_pads_the_level_like_the_js_report() {
        let e = Entry {
            seq: 1,
            t: 0,
            level: diag::Level::Warn,
            msg: "x".into(),
        };
        assert_eq!(log_line(&e, 3600), "1970-01-01 01:00:00 WARN  x");
    }

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("zenith-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn the_log_survives_a_restart_and_a_torn_line() {
        let dir = tmp("log");
        let mut d = Disk::open(&dir).unwrap();
        d.write(&Entry::info("one\ntwo")).unwrap();
        d.file.write_all(b"{\"seq\":2,\"t\":1,\"lev").unwrap();
        d.file.write_all(b"\n").unwrap();
        d.write(&Entry::info(CLOSED)).unwrap();
        let back = read(&dir);
        let msgs: Vec<_> = back.iter().map(Entry::msg).collect();
        assert_eq!(msgs, ["one\ntwo", CLOSED]);
        drop(d);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_run_killed_while_closing_is_not_called_a_crash() {
        let dir = tmp("closing");
        let mut d = Disk::open(&dir).unwrap();
        d.write(&Entry::info(CLOSING)).unwrap();
        drop(d);
        init(&dir);
        *disk() = None;
        let msgs: Vec<String> = diag::diag_logs(None)
            .iter()
            .map(|e| e.msg().to_string())
            .collect();
        assert!(msgs.iter().any(|m| m.contains("stopped while closing")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_log_stays_under_two_files_of_one_megabyte() {
        let dir = tmp("log-size");
        let mut d = Disk::open(&dir).unwrap();
        let big = "x".repeat(100_000);
        for i in 0..35 {
            d.write(&Entry::info(&format!("{i} {big}"))).unwrap();
        }
        for f in [FILE, OLD] {
            let len = std::fs::metadata(dir.join(f)).unwrap().len();
            assert!(len > 0 && len <= MAX_BYTES, "{f} {len}");
        }
        let end = last(&dir, 12);
        let begins = |e: &Entry, n: &str| e.msg().starts_with(n);
        assert!(end.len() == 12 && begins(&end[0], "23 ") && begins(&end[11], "34 "));
        drop(d);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_panicking_thread_leaves_a_line_in_the_log() {
        install_panic_hook();
        let run = std::thread::Builder::new()
            .name("doomed".into())
            .spawn(|| panic!("kaboom token=abc"))
            .unwrap();
        assert!(run.join().is_err());
        let _ = std::panic::take_hook();
        let hit = diag::diag_logs(None)
            .into_iter()
            .find(|e| e.msg().contains("kaboom"));
        let hit = hit.expect("no panic in the log");
        assert!(hit.msg().starts_with("[panic] doomed: panicked at"));
        assert!(!hit.msg().contains("abc"), "{}", hit.msg());
    }

    /// Podstawione sekrety idą prawdziwą drogą: dziennik na dysku, raport do schowka i raport o awarii.
    #[test]
    fn planted_secrets_reach_neither_the_log_file_nor_the_reports() {
        let cookie = "SID=kanarek1.a; __Secure-3PSID=kanarek2; SAPISID=kanarek3/x";
        let hash = "SAPISIDHASH 1700000000_kanarek4";
        let lines = [
            format!("kanarek-line {:?}", [("Cookie", cookie), ("Authorization", hash)]),
            format!("kanarek-line request failed, Cookie: {cookie}"),
            format!("kanarek-line Authorization: {hash}"),
            "kanarek-line {\"visitorData\":\"kanarek5\",\"poToken\":\"kanarek6\"}".into(),
            "kanarek-line (https://x.googlevideo.com/videoplayback?itag=251&pot=kanarek7&sig=kanarek8)".into(),
            "kanarek-line proxy http://jan:kanarek9@10.0.0.1:8080".into(),
            "kanarek-line (https://discord.com/api/webhooks/1/kanarek10)".into(),
        ];
        for l in &lines {
            diag::error(format!("{} {l}", crate::crash::CRASH));
        }
        let dir = tmp("secrets");
        let mut d = Disk::open(&dir).unwrap();
        let ours = diag::diag_logs(None).into_iter();
        for e in ours.filter(|e| e.msg().contains("kanarek-line")) {
            d.write(&e).unwrap();
        }
        drop(d);
        let all = read(&dir);
        assert_eq!(all.len(), lines.len());
        let mut out = std::fs::read_to_string(dir.join(FILE)).unwrap();
        out += &native_text(diag::Level::Debug);
        for i in 0..all.len() {
            out += &crate::crash_send::report(&all, i, &dir).to_string();
        }
        std::fs::remove_dir_all(&dir).unwrap();
        let leaked: Vec<_> = (1..=10)
            .filter(|n| out.contains(&format!("kanarek{n}")))
            .collect();
        assert!(leaked.is_empty(), "{leaked:?}\n{out}");
    }

    #[test]
    fn crashes_are_picked_out_of_the_log() {
        let list = (0..8)
            .flat_map(|i| {
                [
                    Entry::info("[zaudio] fine"),
                    Entry::info(&format!("{PANIC} {i}")),
                    Entry::info(&format!("{UI_CRASH} {i}")),
                ]
            })
            .collect();
        let got = crashes(list);
        assert_eq!(got.len(), MAX_CRASHES);
        assert_eq!(got[4].msg(), "[ui crash] 7");
    }

    #[test]
    fn the_bug_form_has_every_option_the_app_fills_in() {
        let form = include_str!("../../.github/ISSUE_TEMPLATE/bug.yml").replace('\r', "");
        let src = include_str!("report.rs");
        let body = |name: &str| {
            let at = src.find(&format!("fn {name}(")).unwrap();
            src[at..at + src[at..].find("\n}").unwrap()].to_string()
        };
        let mut seen = 0;
        for text in [body("form_os"), body("form_install")] {
            let quoted = text.split('"').skip(1).step_by(2);
            for opt in quoted.filter(|q| !matches!(*q, "macos" | "aarch64" | "x86")) {
                assert!(form.contains(&format!("\n        - {opt}\n")), "{opt}");
                seen += 1;
            }
        }
        assert_eq!(seen, 18);
        assert!(form.contains("id: log\n"));
    }

    #[test]
    fn reads_the_distribution_name() {
        let s = "NAME=Fedora\nPRETTY_NAME=\"Fedora Linux 43 (KDE)\"\nID=fedora\n";
        assert_eq!(pretty_name(s).as_deref(), Some("Fedora Linux 43 (KDE)"));
        assert_eq!(pretty_name("ID=x"), None);
    }
}
