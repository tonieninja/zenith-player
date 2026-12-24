//! Prawdziwy yt-dlp, gdy YouTube zmienił coś, czego nie naprawia pakiet reguł. Program jest pobierany dopiero wtedy,
//! sprawdzany kluczem yt-dlp i uruchamiany bez konta; bez pracy przez dwa tygodnie znika z dysku.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::js_box::{Engine, Limits};
use crate::now_secs;
use crate::player::DirectAudio;

/// Kanał: master (każda zmiana w yt-dlp), nightly, stable albo off.
pub const CHANNEL: &str = "zenith_ytdlp";
const USED: &str = "zenith_ytdlp_used";
/// Tak yt-dlp woła nas jako swój silnik JS.
const AS_QJS: &str = "ZENITH_QJS";
const UNUSED: u64 = 14 * 86_400;
const MAX: usize = 80 << 20;

// moduł klucza RSA-4096 „yt-dlp signing key”, AC0CBBE6848D6A873464AF4E57CF65933B5A7581 z public.key w repo yt-dlp
const KEY: &[u8] = include_bytes!("key.bin");

fn repo(channel: Option<&str>) -> Option<&'static str> {
    match channel {
        Some("off") => None,
        Some("stable") => Some("yt-dlp"),
        Some("nightly") => Some("yt-dlp-nightly-builds"),
        _ => Some("yt-dlp-master-builds"),
    }
}

fn asset() -> Option<&'static str> {
    use std::env::consts::{ARCH, OS};
    match (OS, ARCH) {
        ("windows", "x86_64") => Some("yt-dlp.exe"),
        ("windows", "aarch64") => Some("yt-dlp_arm64.exe"),
        ("windows", "x86") => Some("yt-dlp_x86.exe"),
        ("linux", "x86_64") => Some("yt-dlp_linux"),
        ("linux", "aarch64") => Some("yt-dlp_linux_aarch64"),
        ("macos", _) => Some("yt-dlp_macos"),
        _ => None,
    }
}

fn dir() -> Option<PathBuf> {
    Some(crate::host::local_data_dir().ok()?.join("yt-dlp"))
}

// nazwa pliku jest stała, żeby zapora i antywirus nie pytały o każdą wersję osobno
fn exe(dir: &Path) -> PathBuf {
    dir.join(if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    })
}

/// Podpis OpenPGP v4 zrobiony RSA i SHA-512, czyli jedyny rodzaj, jakim yt-dlp podpisuje sumy wydań.
fn signed(data: &[u8], sig: &[u8]) -> bool {
    let check = || -> Option<()> {
        let be16 = |b: &[u8]| {
            Some(usize::from(u16::from_be_bytes(
                b.get(..2)?.try_into().ok()?,
            )))
        };
        let body = sig.strip_prefix(&[0x89])?;
        let body = body.get(2..2 + be16(body)?)?;
        body.starts_with(&[4, 0, 1, 10]).then_some(())?;
        let head = body.get(..6 + be16(&body[4..])?)?;
        let rest = &body[head.len()..];
        // za niepodpisaną częścią są 2 bajty skrótu i długość liczby w bitach
        let number = rest.get(2 + be16(rest)? + 4..)?;
        let mut padded = vec![0; KEY.len().checked_sub(number.len())?];
        padded.extend(number);
        let end = [
            &[4, 0xff],
            &u32::try_from(head.len()).ok()?.to_be_bytes()[..],
        ]
        .concat();
        let key = ring::signature::RsaPublicKeyComponents {
            n: KEY,
            e: &[1, 0, 1],
        };
        let kind = &ring::signature::RSA_PKCS1_2048_8192_SHA512;
        key.verify(kind, &[data, head, &end].concat(), &padded).ok()
    };
    check().is_some()
}

fn sum_of<'a>(sums: &'a str, asset: &str) -> Option<&'a str> {
    sums.lines()
        .filter_map(|l| l.split_once("  "))
        .find(|(_, name)| *name == asset)
        .map(|(sum, _)| sum)
}

async fn get(url: &str, max: usize) -> Result<Vec<u8>, String> {
    let http = crate::player::client("ZenithPlayer", 120, true).ok_or("no http client")?;
    let mut res = http.get(url).send().await.map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("HTTP {}", res.status()));
    }
    let mut out = Vec::new();
    while let Some(part) = res.chunk().await.map_err(|e| e.to_string())? {
        if out.len() + part.len() > max {
            return Err("too large".into());
        }
        out.extend_from_slice(&part);
    }
    Ok(out)
}

// program ma kilkadziesiąt MB, więc suma i pobieranie idą po kawałku, a nie przez pamięć
fn is(file: &Path, sum: &str) -> bool {
    let hex = |b: [u8; 32]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
    crate::fsx::sha256(file).is_ok_and(|b| hex(b) == sum)
}

async fn download(url: &str, to: &Path) -> Result<(), String> {
    use std::io::Write;
    // wolne łącze ma dostać cały plik, a przerywa dopiero to, które stanęło
    let stall = Duration::from_secs(30);
    let http = crate::player::client("ZenithPlayer", 3600, true).ok_or("no http client")?;
    let got = tokio::time::timeout(stall, http.get(url).send()).await;
    let mut res = got.map_err(|_| "no answer")?.map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("HTTP {}", res.status()));
    }
    let mut out = std::fs::File::create(to).map_err(|e| e.to_string())?;
    let mut size = 0;
    loop {
        let part = tokio::time::timeout(stall, res.chunk()).await;
        let part = part.map_err(|_| "stalled")?.map_err(|e| e.to_string())?;
        let Some(part) = part else { break };
        size += part.len();
        if size > MAX {
            return Err("too large".into());
        }
        out.write_all(&part).map_err(|e| e.to_string())?;
    }
    out.sync_all().map_err(|e| e.to_string())
}

fn put_in_place(part: &Path, exe: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(part, std::fs::Permissions::from_mode(0o755))?;
    }
    std::fs::rename(part, exe)
}

/// Najnowsza wersja z wybranego kanału; bez zmian kończy się na małym pliku z sumami.
async fn refresh(repo: &str, dir: &Path) -> Result<(), String> {
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = ONE.lock().await;
    let asset = asset().ok_or("no build for this system")?;
    let from = format!("https://github.com/yt-dlp/{repo}/releases/latest/download");
    let sums = get(&format!("{from}/SHA2-256SUMS"), 1 << 16).await?;
    if !signed(
        &sums,
        &get(&format!("{from}/SHA2-256SUMS.sig"), 1 << 12).await?,
    ) {
        return Err("wrong signature".into());
    }
    let sums = String::from_utf8(sums).map_err(|e| e.to_string())?;
    let sum = sum_of(&sums, asset).ok_or("no checksum")?;
    if is(&exe(dir), sum) {
        return Ok(());
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let part = exe(dir).with_extension("part");
    let done = match download(&format!("{from}/{asset}"), &part).await {
        Ok(()) if is(&part, sum) => put_in_place(&part, &exe(dir)).map_err(|e| e.to_string()),
        Ok(()) => Err("wrong checksum".into()),
        Err(e) => Err(e),
    };
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done?;
    crate::diag::log(format!("[yt-dlp] new build from {repo}"));
    Ok(())
}

/// Po starcie: nowa wersja dla tych, którym yt-dlp się przydał, a u reszty plik znika.
pub fn start() {
    crate::rt::spawn(async {
        tokio::time::sleep(Duration::from_secs(120)).await;
        let Some(dir) = dir().filter(|d| d.is_dir()) else {
            return;
        };
        let used = crate::prefs::value(USED).and_then(|v| v.parse().ok());
        let old = now_secs().saturating_sub(used.unwrap_or(0)) > UNUSED;
        match repo(crate::prefs::value(CHANNEL).as_deref()) {
            Some(repo) if !old => {
                if let Err(e) = refresh(repo, &dir).await {
                    crate::diag::log(format!("[yt-dlp] update: {e}"));
                }
            }
            _ => drop(std::fs::remove_dir_all(dir)),
        }
    });
}

/// Adres utworu od yt-dlp, gdy wszystkie nasze drogi zawiodły; sam utwór i tak by nie zagrał, więc wolno czekać.
pub async fn find(video_id: &str) -> Option<DirectAudio> {
    let repo = repo(crate::prefs::value(CHANNEL).as_deref())?;
    let dir = dir()?;
    crate::prefs::put(USED, &now_secs().to_string());
    if !exe(&dir).is_file() {
        // osobne zadanie: utwór przestaje czekać po 2 minutach, a plik ściąga się dalej dla następnego
        let at = dir.clone();
        let task = crate::rt::spawn(async move { refresh(repo, &at).await });
        let got = match tokio::time::timeout(Duration::from_secs(120), task).await {
            Ok(done) => done.map_err(|e| e.to_string()).and_then(|r| r),
            Err(_) => Err("still downloading".into()),
        };
        if let Err(e) = got {
            crate::diag::warn(format!("[yt-dlp] not available: {e}"));
            return None;
        }
    }
    match ask(&dir, video_id).await {
        Ok(got) => {
            crate::diag::log(format!("[yt-dlp] found {video_id}"));
            Some(got)
        }
        Err(e) => {
            crate::diag::warn(format!("[yt-dlp] {video_id}: {e}"));
            // może naprawili to dziś; następny utwór dostanie już nową wersję
            crate::rt::spawn(async move { refresh(repo, &dir).await });
            None
        }
    }
}

async fn ask(dir: &Path, video_id: &str) -> Result<DirectAudio, String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut run = tokio::process::Command::new(exe(dir));
    run.args(["--ignore-config", "--no-playlist", "--no-warnings", "-j"])
        .args(["--socket-timeout", "10", "-f", "bestaudio[protocol=https]"])
        .arg("--cache-dir")
        .arg(dir.join("cache"))
        .arg("--js-runtimes")
        .arg(format!("quickjs:{}", me.display()))
        .arg(format!("https://www.youtube.com/watch?v={video_id}"))
        .env(AS_QJS, "1")
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    // adres proxy bywa z hasłem, a listę argumentów widzi każdy program
    if let Some(proxy) = crate::proxy::url_text() {
        run.env("HTTPS_PROXY", &proxy).env("HTTP_PROXY", &proxy);
    }
    #[cfg(windows)]
    run.creation_flags(0x0800_0000);
    run.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let child = run.spawn().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let _family = family(&child);
    let out = tokio::time::timeout(Duration::from_secs(60), child.wait_with_output())
        .await
        .map_err(|_| "timed out")?
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr);
        return Err(said
            .lines()
            .last()
            .unwrap_or("failed")
            .chars()
            .take(200)
            .collect());
    }
    read(&out.stdout).ok_or_else(|| "no audio in the answer".into())
}

/// yt-dlp.exe rozpakowuje się i startuje drugi proces; zadanie kończy oba, gdy minie czas albo zamknie się Zenith.
#[cfg(windows)]
fn family(child: &tokio::process::Child) -> Option<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects as jobs;
    // SAFETY: uchwyt zadania jest nowy i od razu ma jednego właściciela, a struktura ma rozmiar swojej klasy
    unsafe {
        let job = jobs::CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return None;
        }
        let job = OwnedHandle::from_raw_handle(job);
        let mut info: jobs::JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = jobs::JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let limits = jobs::JobObjectExtendedLimitInformation;
        let size = std::mem::size_of_val(&info) as u32;
        let info = std::ptr::from_ref(&info).cast();
        (jobs::SetInformationJobObject(job.as_raw_handle(), limits, info, size) != 0
            && jobs::AssignProcessToJobObject(job.as_raw_handle(), child.raw_handle()?) != 0)
            .then_some(job)
    }
}

fn read(json: &[u8]) -> Option<DirectAudio> {
    let v: Value = serde_json::from_slice(json).ok()?;
    let url = v["url"].as_str()?;
    let host = reqwest::Url::parse(url).ok()?;
    let ours = host.scheme() == "https" && host.host_str()?.ends_with(".googlevideo.com");
    let user_agent = v["http_headers"]["User-Agent"].as_str()?;
    ours.then(|| DirectAudio {
        url: url.into(),
        user_agent: user_agent.into(),
    })
}

/// yt-dlp potrzebuje silnika JS w osobnym programie; dostaje nasz, w tej samej piaskownicy co wtyczki.
pub fn run_child() -> bool {
    if std::env::var_os(AS_QJS).is_none() {
        return false;
    }
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if first.as_deref() == Some("--script".as_ref()) {
        let code = args.next().map(std::fs::read_to_string);
        if let Some(Err(e)) = code.map(|c| c.map_err(|e| e.to_string()).and_then(|c| script(&c))) {
            eprintln!("{e}");
            std::process::exit(1);
        }
    } else {
        println!("QuickJS-ng version 0.12.0");
    }
    true
}

fn script(code: &str) -> Result<(), String> {
    let mut js = Engine::start(Limits {
        memory: 768 << 20,
        stack: 64 << 20,
        full: true,
        must_lock: false,
    })?;
    let print = |op: &str, text: Option<String>, _: Option<String>| {
        if op == "print" {
            println!("{}", text.unwrap_or_default());
        }
        Ok(None)
    };
    js.eval(include_str!("shim.js"), 1000, &print)?;
    js.eval(code, 45_000, &print).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUMS: &[u8] = include_bytes!("SHA2-256SUMS");
    const SIG: &[u8] = include_bytes!("SHA2-256SUMS.sig");

    #[test]
    fn only_checksums_signed_by_yt_dlp_are_accepted() {
        assert!(signed(SUMS, SIG));
        let mut other = SUMS.to_vec();
        other[0] ^= 1;
        assert!(!signed(&other, SIG));
        for cut in 0..SIG.len() {
            assert!(!signed(SUMS, &SIG[..cut]), "{cut}");
        }
    }

    #[test]
    fn the_checksum_belongs_to_the_exact_file() {
        let sums = std::str::from_utf8(SUMS).unwrap();
        assert!(sum_of(sums, "yt-dlp.exe").unwrap().starts_with("a43298ed"));
        assert!(sum_of(sums, "yt-dlp_linux")
            .unwrap()
            .starts_with("518a0e9b"));
        assert_eq!(sum_of(sums, "yt-dlp_lin"), None);
    }

    #[test]
    fn only_youtube_addresses_come_back() {
        let said = |url: &str| {
            let v = serde_json::json!({ "url": url, "http_headers": { "User-Agent": "UA" } });
            read(v.to_string().as_bytes()).map(|a| a.user_agent)
        };
        assert_eq!(
            said("https://rr1.googlevideo.com/videoplayback?x").as_deref(),
            Some("UA")
        );
        assert_eq!(said("https://example.org/x"), None);
        assert_eq!(said("https://evilgooglevideo.com/x"), None);
        assert_eq!(said("http://rr1.googlevideo.com/x"), None);
        assert!(read(b"ERROR").is_none());
    }

    #[test]
    fn it_runs_scripts_that_print() {
        assert_eq!(script("console.log(JSON.stringify({ a: 1 }))"), Ok(()));
        assert!(script("throw new Error('x')").is_err());
        let clone = "const a = { n: [1, /x/g], m: new Map([['k', { v: 2n }]]) }; a.self = a;
            const b = structuredClone(a); a.n.push(3); a.m.get('k').v = 0n;
            if (b.self !== b || b.n.length !== 2 || !b.n[1].test('x') || b.m.get('k').v !== 2n) throw new Error('clone');";
        assert_eq!(script(clone), Ok(()));
    }
}
