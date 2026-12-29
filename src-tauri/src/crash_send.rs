//! Raporty o awariach z poprzednich uruchomień i licznik instalacji idą na serwer Zenitha, chyba że użytkownik je wyłączył.

use crate::diag::{Entry, Level};
use serde_json::json;
use std::path::Path;
use std::time::Duration;

const URL: &str = "https://crash.zenithplayer.me/v1/crash";
/// Czas ostatniego wysłanego wpisu, żeby ta sama awaria nie szła dwa razy.
const SENT: &str = "sent";
/// Wersja, którą licznik instalacji już policzył.
const HELLO: &str = "hello";
const MAX_PER_START: usize = 3;
const LOG_TAIL: usize = 80;
const MAX_DUMP: u64 = 512 << 10;
/// Wartość „false” albo „0” pod tym kluczem wyłącza wysyłkę (przełącznik na ekranie startowym i w ustawieniach).
pub const PREF: &str = "zenith_crash_reports";

pub fn start(log_dir: &Path) {
    let dir = log_dir.to_path_buf();
    let _ = std::thread::Builder::new()
        .name("zenith-crash-send".into())
        .spawn(move || {
            // start aplikacji ma pierwszeństwo przed siecią
            std::thread::sleep(Duration::from_secs(20));
            // przed końcem powitania i przed odpowiedzią po aktualizacji użytkownik nie miał jak odmówić
            if matches!(crate::prefs::value(PREF).as_deref(), Some("false" | "0"))
                || crate::prefs::value("zenith_onboarding_done").is_none()
                || crate::from4::asks_about_reports()
                || crate::native_audio::is_private()
            {
                return;
            }
            let url = std::env::var("ZENITH_CRASH_URL").unwrap_or_else(|_| URL.into());
            hello(&dir, &url.replace("/v1/crash", "/v1/hello"));
            send(&dir, &url);
        });
}

fn kind(e: &Entry) -> Option<&'static str> {
    if e.level() != Level::Error {
        return None;
    }
    let m = e.msg();
    [
        (crate::report::PANIC, "panic"),
        (crate::report::UI_CRASH, "ui"),
        (crate::crash::CRASH, "native"),
        (crate::crash::HANG, "hang"),
    ]
    .into_iter()
    .find_map(|(p, k)| m.starts_with(p).then_some(k))
}

fn send(dir: &Path, url: &str) {
    let all = crate::report::read(dir);
    let sent_file = dir.join("crash").join(SENT);
    let sent: u64 = std::fs::read_to_string(&sent_file)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
    {
        Ok(c) => c,
        Err(_) => return,
    };
    let todo: Vec<usize> = (0..all.len())
        .filter(|&i| all[i].t() > sent && kind(&all[i]).is_some())
        .collect();
    // po serii awarii najnowsze mówią najwięcej
    for &i in todo.iter().rev().take(MAX_PER_START).rev() {
        let body = report(&all, i, &dir.join("crash"));
        // 4xx to raport, którego serwer nigdy nie przyjmie; ponawianie nic nie da
        let ok = client
            .post(url)
            .json(&body)
            .send()
            .is_ok_and(|r| r.status().is_success() || r.status().is_client_error());
        if !ok {
            return;
        }
        let _ = std::fs::write(&sent_file, all[i].t().to_string());
    }
    if let Some(&last) = todo.last() {
        let _ = std::fs::write(&sent_file, all[last].t().to_string());
    }
}

/// Licznik instalacji: raz na wersję tylko wersja, system i architektura, bez identyfikatora.
fn hello(dir: &Path, url: &str) {
    let mark = dir.join("crash").join(HELLO);
    let was = std::fs::read_to_string(&mark).ok();
    let v = env!("CARGO_PKG_VERSION");
    if was.as_deref().map(str::trim) == Some(v) {
        return;
    }
    let body = json!({
        "app": v,
        "os": chars(&crate::report::os_name(), 80).replace('|', " "),
        "arch": std::env::consts::ARCH,
        "first": was.is_none(),
    });
    let ok = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .ok()
        .and_then(|c| c.post(url).json(&body).send().ok())
        .is_some_and(|r| r.status().is_success() || r.status().is_client_error());
    if ok {
        let _ = std::fs::write(mark, v);
    }
}

pub(crate) fn report(all: &[Entry], i: usize, crash_dir: &Path) -> serde_json::Value {
    let e = &all[i];
    let k = kind(e).unwrap_or("native");
    let msg = e.msg().split_once(' ').map_or("", |x| x.1);
    let place = msg
        .split_whitespace()
        .find(|w| w.contains("+0x"))
        .unwrap_or_default();
    let log: Vec<String> = all[i.saturating_sub(LOG_TAIL)..i]
        .iter()
        .map(|e| chars(&no_ids(&crate::diag::anonymize(e.msg())), 600))
        .collect();
    let plugins: Vec<String> = crate::prefs::value("zenith_plugins_enabled")
        .and_then(|s| serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&s).ok())
        .map(|m| {
            m.into_iter()
                .filter(|(_, v)| v == true)
                .map(|(k, _)| chars(&k, 60))
                .take(100)
                .collect()
        })
        .unwrap_or_default();
    // okno, które po chwili samo wróciło, to co innego niż program zamknięty siłą
    let mut next = all[i + 1..].iter().map(Entry::msg);
    let back = next
        .find(|m| m.starts_with(crate::crash::HANG))
        .and_then(|m| m.split_once("is back"))
        .filter(|_| k == "hang")
        .map_or(String::new(), |m| format!(", back{}", m.1));
    let mut body = json!({
        "app": env!("CARGO_PKG_VERSION"),
        "os": chars(&crate::report::os_name(), 80),
        "arch": std::env::consts::ARCH,
        "gpu": chars(&gpu(), 120),
        "kind": k,
        "place": chars(place, 200),
        "summary": chars(&no_ids(&crate::diag::anonymize(msg)), 600) + &back,
        "plugins": plugins,
        "log": log,
    });
    if let Some(d) = dump(crash_dir, e.t(), k) {
        use base64::Engine as _;
        body["dump"] = base64::engine::general_purpose::STANDARD.encode(d).into();
    }
    body
}

/// Zrzut nazwany czasem zebrania (native) albo zawieszenia (hang), najbliższy wpisowi w logu.
fn dump(crash_dir: &Path, t: u64, kind: &str) -> Option<Vec<u8>> {
    let prefix = if kind == "hang" { "hang-" } else { "" };
    if !matches!(kind, "native" | "hang") {
        return None;
    }
    let best = std::fs::read_dir(crash_dir)
        .ok()?
        .flatten()
        .filter_map(|f| {
            let name = f.file_name().to_string_lossy().into_owned();
            let stamp: u64 = name
                .strip_prefix(prefix)?
                .strip_suffix(".dmp")?
                .parse()
                .ok()?;
            (stamp.abs_diff(t) <= 5).then_some(f.path())
        })
        .next()?;
    (std::fs::metadata(&best).ok()?.len() <= MAX_DUMP).then(|| std::fs::read(best).ok())?
}

fn chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// ID utworów, list i plików (11+ znaków z cyfrą, „_” lub „-”) zamienia na `<id>`; zwykłe słowa zostają.
/// Co dziesiąte ID filmu ma same litery: zdradzają je trzy wielkie w środku, których nie ma np. „PlaybackEnd”.
fn no_ids(s: &str) -> String {
    let id_char = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let mut out = String::with_capacity(s.len());
    let mut word = String::new();
    let flush = |w: &mut String, out: &mut String| {
        let looks = w.len() >= 11
            && w.chars()
                .any(|c| c.is_ascii_digit() || c == '_' || c == '-')
            || w.len() == 11
                && w.contains(|c: char| c.is_ascii_lowercase())
                && w[1..].matches(|c: char| c.is_ascii_uppercase()).count() >= 3;
        out.push_str(if looks { "<id>" } else { w });
        w.clear();
    };
    for c in s.chars() {
        if id_char(c) {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// `Software\<publisher>\<productName>` z `tauri.conf.json`, tak jak składają go oba instalatory.
#[cfg(windows)]
const INSTALLER_KEY: &str = r"Software\Zenith Player\Zenith";

/// Odmowę z instalatora przenosi do ustawień raz; potem rządzi już przełącznik w aplikacji.
#[cfg(windows)]
pub fn take_installer_choice() {
    use windows_sys::Win32::System::Registry::{RegDeleteKeyValueW, HKEY_CURRENT_USER};
    if reg_text(HKEY_CURRENT_USER, INSTALLER_KEY, "NoReports").as_deref() != Some("1") {
        return;
    }
    crate::prefs::put(PREF, "0");
    if crate::prefs::value(PREF).as_deref() == Some("0") {
        let (key, name) = (wide(INSTALLER_KEY), wide("NoReports"));
        // SAFETY: obie nazwy kończą się zerem i żyją dłużej niż wywołanie
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) };
    }
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

#[cfg(windows)]
fn reg_text(
    root: windows_sys::Win32::System::Registry::HKEY,
    key: &str,
    name: &str,
) -> Option<String> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_SZ};
    let (key, name) = (wide(key), wide(name));
    let mut buf = [0u16; 256];
    let mut len = (buf.len() * 2) as u32;
    // SAFETY: klucz i nazwa kończą się zerem, a len to rozmiar buf w bajtach
    let r = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut len,
        )
    };
    let n = (len as usize / 2).saturating_sub(1);
    (r == 0 && n > 0).then(|| String::from_utf16_lossy(&buf[..n]))
}

#[cfg(windows)]
fn gpu() -> String {
    use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE;
    let class = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let names: Vec<String> = (0..4)
        .filter_map(|i| {
            reg_text(
                HKEY_LOCAL_MACHINE,
                &format!(r"{class}\{i:04}"),
                "DriverDesc",
            )
        })
        // karty, które Windows dokłada do zdalnego pulpitu i wirtualnych ekranów, nic nie mówią
        .filter(|n| !n.contains("Basic Display") && !n.contains("Remote Display"))
        .collect();
    names.join(", ")
}

#[cfg(target_os = "linux")]
fn gpu() -> String {
    let vendor = |v: &str| match v.trim() {
        "0x10de" => "NVIDIA",
        "0x1002" => "AMD",
        "0x8086" => "Intel",
        _ => "other",
    };
    (0..4)
        .filter_map(|i| {
            let dev = format!("/sys/class/drm/card{i}/device");
            let v = std::fs::read_to_string(format!("{dev}/vendor")).ok()?;
            let d = std::fs::read_to_string(format!("{dev}/device")).unwrap_or_default();
            Some(format!("{} {}", vendor(&v), d.trim()))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(not(any(windows, target_os = "linux")))]
fn gpu() -> String {
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_leave_the_log_but_words_stay() {
        let s = "[zaudio] open heG0IUtDMQL at PLrAXtmErZgOeiKm4sgNOknGvNjby9efdf, PlaybackEnd 0xC0000005";
        assert_eq!(
            no_ids(s),
            "[zaudio] open <id> at <id>, PlaybackEnd 0xC0000005"
        );
        assert_eq!(no_ids("onnxruntime.dll+0xab033"), "onnxruntime.dll+0xab033");
        assert_eq!(
            no_ids("ok for aBcDefGhiJk, Voicemeeter"),
            "ok for <id>, Voicemeeter"
        );
    }

    #[test]
    fn a_crash_report_has_its_place_dump_and_scrubbed_log() {
        let dir = std::env::temp_dir().join(format!("zenith-crash-send-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("1000.dmp"), b"MDMP").unwrap();
        let all = vec![
            Entry::at(990, Level::Info, "[zaudio] play heG0IUtDMQL"),
            Entry::at(
                1000,
                Level::Error,
                "[crash] native exception 0xC0000005 at onnxruntime.dll+0xab033",
            ),
        ];
        let r = report(&all, 1, &dir);
        assert_eq!(r["kind"], "native");
        assert_eq!(r["place"], "onnxruntime.dll+0xab033");
        assert_eq!(r["log"], json!(["[zaudio] play <id>"]));
        assert_eq!(r["dump"], "TURNUA==");
        assert_eq!(
            kind(&Entry::at(
                1,
                Level::Warn,
                "[hang] main thread is back after 12 s"
            )),
            None
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_hang_report_says_if_the_window_came_back() {
        let at = |s: &str| Entry::at(1000, Level::Error, s);
        let hang = "[hang] main thread has not responded for 10 s";
        let back = at("[hang] main thread is back after 12.4 s");
        let all = [at(hang), at("[app] x"), back, at(hang)];
        let said = |i| report(&all, i, Path::new("none"))["summary"].clone();
        let stuck = "main thread has not responded for 10 s";
        assert_eq!(said(0), format!("{stuck}, back after 12.4 s"));
        assert_eq!(said(3), stuck);
        let at = "at libwayland.client.so.0+0x6A1C < zenith+0x52F1B30";
        let all = [Entry::at(1000, Level::Error, &format!("{hang} {at}"))];
        let r = report(&all, 0, Path::new("none"));
        assert_eq!(r["place"], "libwayland.client.so.0+0x6A1C");
        assert_eq!(r["summary"], format!("{stuck} {at}"));
    }

    /// Serwer na jedno żądanie: zwraca adres i treść, którą dostał.
    fn one_post(path: &str) -> (String, std::thread::JoinHandle<String>) {
        use std::io::{Read, Write};
        let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}{path}", srv.local_addr().unwrap());
        let got = std::thread::spawn(move || {
            let (mut c, _) = srv.accept().unwrap();
            let mut buf = vec![0; 64 << 10];
            let mut n = 0;
            while !String::from_utf8_lossy(&buf[..n]).contains("\r\n\r\n{")
                || !buf[..n].ends_with(b"}")
            {
                n += c.read(&mut buf[n..]).unwrap();
            }
            c.write_all(b"HTTP/1.1 201 Created\r\ncontent-length: 2\r\n\r\n{}")
                .unwrap();
            let text = String::from_utf8_lossy(&buf[..n]).into_owned();
            text[text.find("\r\n\r\n").unwrap() + 4..].to_string()
        });
        (url, got)
    }

    #[test]
    fn an_install_is_counted_once_per_version_without_an_id() {
        let dir = std::env::temp_dir().join(format!("zenith-hello-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("crash")).unwrap();
        let (url, got) = one_post("/v1/hello");
        hello(&dir, &url);
        let body: serde_json::Value = serde_json::from_str(&got.join().unwrap()).unwrap();
        let mut keys: Vec<_> = body.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["app", "arch", "first", "os"]);
        assert_eq!(body["first"], true);
        // ta sama wersja drugi raz nie łączy się wcale
        hello(&dir, "http://127.0.0.1:9/v1/hello");
        std::fs::write(dir.join("crash").join(HELLO), "0.0.1").unwrap();
        let (url, got) = one_post("/v1/hello");
        hello(&dir, &url);
        let body: serde_json::Value = serde_json::from_str(&got.join().unwrap()).unwrap();
        assert_eq!(body["first"], false, "an update is not a new install");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_crash_is_sent_once_with_only_the_fields_the_server_takes() {
        let dir = std::env::temp_dir().join(format!("zenith-crash-once-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("crash")).unwrap();
        let line = |t: u64, level: &str, msg: &str| {
            json!({"seq": 0, "t": t, "level": level, "msg": msg}).to_string()
        };
        let log = [
            line(5, "info", "[zenith] start"),
            line(6, "error", "[panic] main: index out of bounds"),
        ];
        std::fs::write(dir.join("zenith.log"), log.join("\n") + "\n").unwrap();
        let (url, got) = one_post("/v1/crash");
        send(&dir, &url);
        let body: serde_json::Value = serde_json::from_str(&got.join().unwrap()).unwrap();
        // serwer odrzuca każde inne pole
        let known = [
            "app", "os", "arch", "gpu", "kind", "place", "summary", "plugins", "log", "dump",
        ];
        assert!(body
            .as_object()
            .unwrap()
            .keys()
            .all(|k| known.contains(&k.as_str())));
        assert_eq!(body["kind"], "panic");
        assert_eq!(
            std::fs::read_to_string(dir.join("crash").join(SENT)).unwrap(),
            "6"
        );
        // drugi start nie ma już czego wysłać, więc nie łączy się wcale
        send(&dir, "http://127.0.0.1:9/v1/crash");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
