//! Aktualizacje: `latest.json` z wydania, podpis minisign, paczka na dysku i instalacja przy zamknięciu.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use base64::Engine;
use minisign_verify::{PublicKey, Signature};
use serde::Deserialize;
use sha2::{Digest, Sha256};

const PUBKEY: &str = "RWSbKBM6p49T/dub/IPCVjL6Tmu0YHAddHe7aNhjsiOw092RI5AIORGU";
pub(crate) const FEED: &str =
    "https://github.com/tonieninja/zenith-player/releases/latest/download/latest.json";
// strona składa ten plik z ostatniego wydania, także próbnego, które releases/latest na GitHubie pomija
const BETA_FEED: &str = "https://zenithplayer.me/beta/latest.json";
const HOLD_SECS: i64 = 24 * 3600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Nsis,
    Msi,
    Portable,
    AppImage,
    Deb,
    Rpm,
    Mac,
    /// Scoop, Flatpak, AUR, Nix, install.sh: pliku pilnuje menedżer pakietów albo skrypt.
    Managed,
}

// Znacznik podmienia w gotowym exe `tauri bundle` i scripts/bundle-type-variant.mjs, a w pliku może być tylko jeden.
// `mut` i volatile, bo inaczej kompilator wpisałby porównanie na stałe
#[used]
static mut BUNDLE_MARK: &str = "__TAURI_BUNDLE_TYPE_VAR_UNK";

fn bundle_mark() -> &'static str {
    // SAFETY: nikt nie pisze do tego napisu w działającym programie
    let mark = unsafe { std::ptr::read_volatile(&raw const BUNDLE_MARK) };
    mark.rsplit('_').next().unwrap_or("")
}

/// Rodzaj instalacji dla całego programu.
pub fn kind() -> Kind {
    let Ok(exe) = std::env::current_exe() else {
        return Kind::Managed;
    };
    // te paczki mają binarkę z .deb, więc bez tego Zenith wołałby dpkg w Arch Linuksie
    if cfg!(target_os = "linux")
        && (std::env::var_os("FLATPAK_ID").is_some()
            || crate::repackaged_deb()
            || exe.starts_with("/nix/store"))
    {
        return Kind::Managed;
    }
    kind_of(bundle_mark(), &exe)
}

fn kind_of(mark: &str, exe: &Path) -> Kind {
    if cfg!(target_os = "macos") {
        return match app_bundle(exe) {
            Some(_) => Kind::Mac,
            None => Kind::Managed,
        };
    }
    match mark {
        "NSS" => Kind::Nsis,
        "MSI" => Kind::Msi,
        "APP" => Kind::AppImage,
        "DEB" => Kind::Deb,
        "RPM" => Kind::Rpm,
        _ if cfg!(windows) && !under_scoop(exe) => Kind::Portable,
        _ => Kind::Managed,
    }
}

pub fn is_portable() -> bool {
    !cfg!(debug_assertions) && kind() == Kind::Portable
}

// Zenith.app/Contents/MacOS/zenith-player
fn app_bundle(exe: &Path) -> Option<PathBuf> {
    exe.ancestors()
        .nth(3)
        .filter(|a| a.extension().is_some_and(|e| e == "app"))
        .map(Path::to_path_buf)
}

// Scoop trzyma exe w apps\<app>\<wersja>; podmiana rozjechałaby się z manifestem, więc aktualizuje scoop update
pub(crate) fn under_scoop(exe: &Path) -> bool {
    exe.ancestors().nth(3).is_some_and(|apps| {
        apps.file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("apps"))
            && apps.with_file_name("shims").is_dir()
    })
}

/// Plik albo pakiet .app, który podmieniamy sami; None: robi to instalator.
fn target(kind: Kind) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    match kind {
        Kind::Portable => Some(exe),
        Kind::AppImage => std::env::var_os("APPIMAGE").map(PathBuf::from),
        Kind::Mac => app_bundle(&exe),
        _ => None,
    }
}

pub(crate) fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".zenith-write-test-{}", std::process::id()));
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// Zenith umie podmienić tę instalację, choćby po pytaniu systemu o zgodę.
pub fn can_install() -> bool {
    let k = kind();
    match k {
        Kind::Managed => false,
        Kind::Portable | Kind::AppImage => can_install_quietly(),
        Kind::Deb => !cfg!(debug_assertions) && has_pkexec(),
        Kind::Rpm => !cfg!(debug_assertions) && has_pkexec() && !rpm_wants_signature(),
        _ => !cfg!(debug_assertions),
    }
}

// Debian ma pkexec w osobnej paczce; bez niego Zenith zamknąłby się tylko po to, żeby wrócić w starej wersji
fn has_pkexec() -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("pkexec").is_file()))
}

/// rpm 6 (Fedora 45+) odrzuca niepodpisaną paczkę; wtedy zostaje link do wydania.
pub(crate) fn rpm_wants_signature() -> bool {
    static WANTS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *WANTS.get_or_init(|| {
        Command::new("rpm")
            .args(["--eval", "%{_pkgverify_level}"])
            .output()
            .is_ok_and(|o| {
                matches!(
                    String::from_utf8_lossy(&o.stdout).trim(),
                    "signature" | "all"
                )
            })
    })
}

/// Bez UAC i hasła, czyli w tle przy zamykaniu; deb, rpm i msi zawsze pytają.
pub fn can_install_quietly() -> bool {
    let k = kind();
    !cfg!(debug_assertions)
        && match k {
            Kind::Nsis => true,
            Kind::Msi | Kind::Deb | Kind::Rpm | Kind::Managed => false,
            _ => target(k).is_some_and(|t| t.parent().is_some_and(writable)),
        }
}

fn key(kind: Kind, arch: &str) -> Option<String> {
    let arch = if arch == "x86" { "i686" } else { arch };
    let (os, suffix) = match kind {
        Kind::Nsis => ("windows", "-nsis"),
        Kind::Msi => ("windows", "-msi"),
        Kind::Portable => ("windows", "-portable"),
        Kind::AppImage => ("linux", "-appimage"),
        Kind::Deb => ("linux", "-deb"),
        Kind::Rpm => ("linux", "-rpm"),
        Kind::Mac => ("darwin", ""),
        Kind::Managed => return None,
    };
    Some(format!("{os}-{arch}{suffix}"))
}

/// 32-bitowy Zenith na 64-bitowym Windowsie przechodzi na x64; folder i dane zostają te same.
/// Zostaje przy swoim, gdy ma wtyczki VST, bo 32-bitowych nie wczytałaby żadna inna wersja.
fn arch_for(kind: Kind, own: &'static str, system: Option<&str>, vst: bool) -> &'static str {
    let moves = own == "x86" && system == Some("AMD64") && !vst;
    if moves && matches!(kind, Kind::Nsis | Kind::Portable) {
        "x86_64"
    } else {
        own
    }
}

fn arch(kind: Kind) -> &'static str {
    let own = std::env::consts::ARCH;
    // Windows ustawia tę zmienną tylko programom 32-bitowym na 64-bitowym systemie
    let system = std::env::var("PROCESSOR_ARCHITEW6432").ok();
    let vst = crate::prefs::value("zenith_vst").is_some_and(|v| v.len() > 2);
    arch_for(kind, own, system.as_deref(), vst)
}

#[derive(Deserialize)]
struct Asset {
    url: String,
    signature: String,
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
    pub_date: Option<String>,
    platforms: HashMap<String, Asset>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub version: String,
    published: Option<i64>,
    url: String,
    signature: String,
}

fn parse(v: &str) -> Option<semver::Version> {
    semver::Version::parse(v.trim().trim_start_matches(['v', 'V'])).ok()
}

pub(crate) fn seconds(date: &str) -> Option<i64> {
    let rfc = &time::format_description::well_known::Rfc3339;
    let date = time::OffsetDateTime::parse(date, rfc).ok()?;
    Some(date.unix_timestamp())
}

/// Paczka z manifestu, jeśli jest nowsza i zrobiona dla tej instalacji.
fn offer(m: Manifest, current: &str, key: &str) -> Option<Package> {
    if parse(&m.version)? <= parse(current)? {
        return None;
    }
    let mut platforms = m.platforms;
    let a = platforms.remove(key)?;
    Some(Package {
        version: m.version,
        published: m.pub_date.as_deref().and_then(seconds),
        url: a.url,
        signature: a.signature,
    })
}

type Found = Result<Option<Package>, String>;

async fn ask(feed: &str, current: &str, key: &str) -> Found {
    let http = crate::player::client("ZenithPlayer", 10, true).ok_or("no http client")?;
    let res = http.get(feed).send().await.map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("update feed HTTP {}", res.status()));
    }
    let m = crate::rules::body(res, 1 << 20).await?;
    let m = serde_json::from_slice(&m).map_err(|e| e.to_string())?;
    Ok(offer(m, current, key))
}

// milczenie jednego źródła nie znaczy, że nowszej wersji nie ma, więc wtedy liczy się jego błąd
fn newest(a: Found, b: Found) -> Found {
    match (a, b) {
        (Ok(Some(a)), Ok(Some(b))) => Ok(Some(if parse(&b.version) > parse(&a.version) {
            b
        } else {
            a
        })),
        (Ok(Some(p)), _) | (_, Ok(Some(p))) => Ok(Some(p)),
        (Err(e), _) | (_, Err(e)) => Err(e),
        _ => Ok(None),
    }
}

fn finished(p: Option<Package>) -> Option<Package> {
    p.filter(|p| !p.version.contains('-'))
}

/// Nowsza paczka dla tej instalacji; `beta` patrzy też na wydania próbne.
pub async fn find(current: &str, beta: bool) -> Found {
    let kind = kind();
    let Some(key) = key(kind, arch(kind)) else {
        return Ok(None);
    };
    let stable = ask(FEED, current, &key).await;
    if !beta {
        return match stable {
            // bez konta na GitHubie zostaje domena, którą da się przepiąć na inny serwer
            Err(e) => ask(BETA_FEED, current, &key).await.map(finished).or(Err(e)),
            found => found,
        };
    }
    newest(stable, ask(BETA_FEED, current, &key).await)
}

impl Package {
    /// Doba na wycofanie wadliwego wydania, zanim rozejdzie się samo; wersje próbne nie czekają.
    pub fn held(&self) -> bool {
        self.held_at(crate::db::now_ms() / 1000)
    }

    fn held_at(&self, now: i64) -> bool {
        !self.version.contains('-') && self.published.is_some_and(|p| now - p < HOLD_SECS)
    }
}

// skrót łapie podmianę pliku na dysku między pobraniem a instalacją przy zamknięciu
struct Staged {
    version: String,
    file: PathBuf,
    sha: [u8; 32],
}

static STAGED: Mutex<Option<Staged>> = Mutex::new(None);
static RELAUNCH: AtomicBool = AtomicBool::new(false);
static APPLYING: Mutex<()> = Mutex::new(());

fn staged() -> std::sync::MutexGuard<'static, Option<Staged>> {
    STAGED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Wersja, która czeka na zamknięcie programu.
pub fn waiting() -> Option<String> {
    staged().as_ref().map(|s| s.version.clone())
}

pub fn forget() {
    if let Some(s) = staged().take() {
        let _ = std::fs::remove_file(&s.file);
    }
}

// katalog cache, nie temp: /tmp bywa w tmpfs, czyli paczka zajmowałaby RAM
fn stage_dir() -> Result<PathBuf, String> {
    let dir = crate::host::cache_dir()
        .map_err(|e| e.to_string())?
        .join("update");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

// obok paczki: jej wersja i wersja, którą program próbował zainstalować przy ostatnim zamknięciu
const READY: &str = "ready.txt";
const TRIED: &str = "tried.txt";

/// Po starcie: paczka, której instalator już użył, i stary exe odłożony przy podmianie. Nowsza czeka na `prepare`.
/// Oddaje powód (bywa pusty), gdy instalacja przy ostatnim zamknięciu się nie udała.
pub fn clean_up(current: &str) -> Option<String> {
    let mut failed = None;
    if let Ok(dir) = crate::host::cache_dir() {
        let update = dir.join("update");
        let newer = |f: &str| {
            std::fs::read_to_string(update.join(f)).is_ok_and(|v| parse(&v) > parse(current))
        };
        let tried = std::fs::read_to_string(update.join(TRIED)).unwrap_or_default();
        failed = unfinished(&tried, current);
        // skrypt dopisuje kod dopiero po pytaniu o hasło, więc sama wersja znaczy, że instalacja trwa
        if matches!(kind(), Kind::Deb | Kind::Rpm) && failed.as_deref() == Some("") {
            return None;
        }
        if let Some(why) = &failed {
            crate::diag::warn(format!("[zenith] the last update did not install: {why}"));
        }
        let _ = std::fs::remove_file(update.join(TRIED));
        if !newer(READY) {
            let _ = std::fs::remove_dir_all(&update);
        }
        // plik z wersji 4.x
        let _ = std::fs::remove_file(dir.join("pending-update.bin"));
    }
    if let Some(file) = target(kind()).filter(|f| f.is_file()) {
        let _ = std::fs::remove_file(with_suffix(&file, "old"));
    }
    failed
}

/// TRIED: wersja, a po nieudanej instalacji kod i wyjście narzędzia. None, gdy ta wersja już działa.
fn unfinished(tried: &str, current: &str) -> Option<String> {
    let mut lines = tried.lines().map(str::trim).filter(|l| !l.is_empty());
    let version = parse(lines.next()?)?;
    if version <= parse(current)? {
        return None;
    }
    let code = lines.next().unwrap_or_default();
    Some(match code {
        "126" => "the password window was closed".into(),
        "127" => "wrong password, or no polkit agent to ask for it".into(),
        // pierwsza linia, bo pod nią dpkg dopisuje rady; bez żadnej zostaje kod albo opis naszego błędu
        _ => lines.next().unwrap_or(code).to_string(),
    })
}

fn file_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Nsis => "zenith-setup.exe",
        Kind::Msi => "zenith.msi",
        Kind::Deb => "zenith.deb",
        Kind::Rpm => "zenith.rpm",
        Kind::Mac => "zenith.app.tar.gz",
        _ => "zenith.bin",
    }
}

const MAX_PACKAGE: u64 = 512 << 20;

/// Pobiera paczkę na dysk i sprawdza podpis; `progress` dostaje procent, gdy serwer podał długość.
pub async fn prepare(p: &Package, mut progress: impl FnMut(u8)) -> Result<(), String> {
    use futures_util::StreamExt;
    use tokio::io::AsyncWriteExt;
    if waiting().as_ref() == Some(&p.version) {
        return Ok(());
    }
    let sig = signature(&p.signature, &p.version)?;
    let pk = PublicKey::from_base64(PUBKEY).map_err(|e| e.to_string())?;
    let file = stage_dir()?.join(file_name(kind()));
    let ready = |sha: [u8; 32]| {
        let _ = std::fs::write(file.with_file_name(READY), &p.version);
        *staged() = Some(Staged {
            version: p.version.clone(),
            file: file.clone(),
            sha,
        });
    };
    // pobrana przed wyłączeniem komputera; podpis liczy się od nowa, bo plik leżał bez nadzoru
    let (old, key, of) = (file.clone(), pk.clone(), sig.clone());
    let kept = crate::rt::spawn_blocking(move || signed(&old, key.verify_stream(&of).ok()?));
    if let Ok(Some(sha)) = kept.await {
        ready(sha);
        return Ok(());
    }
    let http = crate::player::client("ZenithPlayer", 30 * 60, true).ok_or("no http client")?;
    let res = http.get(&p.url).send().await.map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("update HTTP {}", res.status()));
    }
    let total = res.content_length().filter(|t| *t > 0);
    let got = async {
        let mut out = tokio::fs::File::create(&file)
            .await
            .map_err(|e| e.to_string())?;
        let mut check = pk.verify_stream(&sig).map_err(|e| e.to_string())?;
        let mut sha = Sha256::new();
        let (mut done, mut last) = (0u64, 0u8);
        let mut body = res.bytes_stream();
        while let Some(part) = body.next().await {
            let part = part.map_err(|e| e.to_string())?;
            check.update(&part);
            sha.update(&part);
            out.write_all(&part).await.map_err(|e| e.to_string())?;
            done += part.len() as u64;
            // podpis sprawdza się na końcu, a do tego czasu podstawiony serwer zapełniałby dysk
            if done > MAX_PACKAGE {
                return Err("update package too big".into());
            }
            let pct = total.map_or(0, |t| (done * 100 / t).min(100) as u8);
            if pct != last {
                last = pct;
                progress(pct);
            }
        }
        out.sync_all().await.map_err(|e| e.to_string())?;
        check.finalize().map_err(|e| e.to_string())?;
        Ok::<[u8; 32], String>(sha.finalize().into())
    }
    .await;
    let sha = got.inspect_err(|_| {
        let _ = std::fs::remove_file(&file);
    })?;
    crate::diag::log(format!("[zenith] update {} downloaded", p.version));
    ready(sha);
    Ok(())
}

/// Skrót pliku, jeśli zgadza się jego podpis.
fn signed(file: &Path, mut check: minisign_verify::StreamVerifier) -> Option<[u8; 32]> {
    use std::io::Read;
    let mut f = std::fs::File::open(file).ok()?;
    let (mut sha, mut buf) = (Sha256::new(), vec![0; 1 << 16]);
    loop {
        match f.read(&mut buf).ok()? {
            0 => break,
            n => {
                check.update(&buf[..n]);
                sha.update(&buf[..n]);
            }
        }
    }
    check.finalize().ok()?;
    Some(sha.finalize().into())
}

/// Podpis kluczem wydań dla małego pliku spoza aktualizacji.
pub(crate) fn verify(data: &[u8], b64: &str) -> Result<(), String> {
    let pk = PublicKey::from_base64(PUBKEY).map_err(|e| e.to_string())?;
    pk.verify(data, &decode(b64)?, false)
        .map_err(|e| e.to_string())
}

fn decode(b64: &str) -> Result<Signature, String> {
    let raw = base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8(raw).map_err(|e| e.to_string())?;
    Signature::decode(&text).map_err(|e| e.to_string())
}

// numer wersji jest w podpisanej części, więc podstawiony latest.json nie wciśnie starszej, dziurawej paczki
fn signature(b64: &str, version: &str) -> Result<Signature, String> {
    let sig = decode(b64)?;
    let signed = sig
        .trusted_comment()
        .split('\t')
        .find_map(|f| f.strip_prefix("version:"))
        .and_then(parse);
    if signed.is_none() || signed != parse(version) {
        return Err("signature is for another version".into());
    }
    Ok(sig)
}

/// Po zamknięciu uruchomi nową wersję.
pub fn relaunch() {
    RELAUNCH.store(true, Ordering::SeqCst);
}

/// Wołane na samym końcu: instalacja w trakcie grania podmieniałaby pliki działającego procesu.
pub fn apply_on_exit() {
    let _g = APPLYING.lock().unwrap_or_else(|e| e.into_inner());
    let Some(s) = staged().take() else { return };
    let relaunch = RELAUNCH.load(Ordering::SeqCst);
    let tried = s.file.with_file_name(TRIED);
    let _ = std::fs::write(&tried, &s.version);
    let done = verified(&s.file, &s.sha).and_then(|()| apply(kind(), &s.file, relaunch));
    if let Err(e) = done {
        // dziennik jest już zamknięty, więc powód czeka w pliku na następny start
        let _ = std::fs::write(&tried, format!("{}\n{e}", s.version));
        // „Uruchom ponownie” ma wrócić z programem, choćby starym
        if let Some(own) = target(kind())
            .or_else(|| std::env::current_exe().ok())
            .filter(|_| relaunch)
        {
            relaunch_after_exit(&own);
        }
    }
}

fn verified(file: &Path, sha: &[u8; 32]) -> Result<(), String> {
    if crate::fsx::sha256(file).map_err(|e| e.to_string())? == *sha {
        Ok(())
    } else {
        Err("staged update changed on disk".into())
    }
}

fn apply(kind: Kind, file: &Path, relaunch: bool) -> Result<(), String> {
    match kind {
        Kind::Nsis | Kind::Msi => run_installer(kind, file, relaunch).map_err(|e| e.to_string()),
        Kind::Deb => elevated("dpkg", "-i", file, relaunch).map_err(|e| e.to_string()),
        Kind::Rpm => elevated("rpm", "-U", file, relaunch).map_err(|e| e.to_string()),
        Kind::Portable | Kind::AppImage => {
            let own = target(kind).ok_or("unknown program file")?;
            swap_exe(&own, file).map_err(|e| e.to_string())?;
            if relaunch {
                relaunch_after_exit(&own);
            }
            Ok(())
        }
        Kind::Mac => {
            let app = target(kind).ok_or("not in an app bundle")?;
            swap_app(&app, file)?;
            if relaunch {
                relaunch_after_exit(&app);
            }
            Ok(())
        }
        Kind::Managed => Err("managed by a package manager".into()),
    }
}

fn installer_script(kind: Kind, pid: u32, relaunch: bool) -> String {
    let start = match (kind, relaunch) {
        (Kind::Msi, true) => {
            "msiexec.exe -ArgumentList '/i',('\"'+$env:ZENITH_SETUP+'\"'),'/passive','AUTOLAUNCHAPP=True'"
        }
        (Kind::Msi, false) => {
            "msiexec.exe -ArgumentList '/i',('\"'+$env:ZENITH_SETUP+'\"'),'/passive'"
        }
        // samo /UPDATE: z /R cicha aktualizacja przy zamykaniu otworzyłaby Zenith z powrotem
        (_, false) => "$env:ZENITH_SETUP -ArgumentList '/S','/UPDATE'",
        (_, true) => "$env:ZENITH_SETUP -ArgumentList '/S','/UPDATE','/R'",
    };
    let wait = format!("Wait-Process -Id {pid} -ErrorAction SilentlyContinue");
    if !relaunch {
        return format!("{wait}; Start-Process -FilePath {start}");
    }
    // instalator odmówił albo zablokował go antywirus: wraca stara wersja; bez odczytu Handle kod wyjścia jest pusty
    format!(
        "{wait}; $p = Start-Process -PassThru -FilePath {start}; if ($p) {{ $null = $p.Handle; $p.WaitForExit() }}; \
         if ($p.ExitCode -ne 0) {{ Start-Process -FilePath $env:ZENITH_RELAUNCH }}"
    )
}

#[cfg(windows)]
fn run_installer(kind: Kind, file: &Path, relaunch: bool) -> std::io::Result<()> {
    crate::remote::hidden_powershell()
        .arg(installer_script(kind, std::process::id(), relaunch))
        .env("ZENITH_SETUP", file)
        .env("ZENITH_RELAUNCH", std::env::current_exe()?)
        .spawn()
        .map(|_| ())
}

#[cfg(not(windows))]
fn run_installer(kind: Kind, _: &Path, relaunch: bool) -> std::io::Result<()> {
    Err(std::io::Error::other(installer_script(kind, 0, relaunch)))
}

/// $1 pid Zenitha, $2 narzędzie, $3 opcja, $4 paczka, $5 plik TRIED, $6 program do uruchomienia albo nic.
const ELEVATED: &str = r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done
said=$(pkexec "$2" "$3" "$4" 2>&1 >/dev/null)
code=$?
[ "$code" -eq 0 ] || printf '\n%s\n%s\n' "$code" "$said" >>"$5"
[ -z "$6" ] || exec "$6""#;

// pyta o hasło po końcu programu: czekające okno nie odpowiadało, a po podmianie current_exe to „… (deleted)”
fn elevated(tool: &str, flag: &str, file: &Path, relaunch: bool) -> std::io::Result<()> {
    let own = if relaunch {
        std::env::current_exe()?
    } else {
        PathBuf::new()
    };
    // osobna sesja, bo w terminalu bez agenta polkit pytanie o hasło zatrzymałoby skrypt w tle na zawsze
    Command::new("setsid")
        .args([
            "sh",
            "-c",
            ELEVATED,
            "sh",
            &std::process::id().to_string(),
            tool,
            flag,
        ])
        .args([file, &file.with_file_name(TRIED), &own])
        .spawn()
        .map(|_| ())
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".");
    s.push(suffix);
    PathBuf::from(s)
}

/// Pod nazwą programu leży zawsze cała stara albo cała nowa wersja, także po zaniku prądu.
fn swap_exe(exe: &Path, package: &Path) -> std::io::Result<()> {
    let new = with_suffix(exe, "new");
    let res = std::fs::metadata(exe)
        .and_then(|old| {
            std::fs::copy(package, &new)?;
            let f = std::fs::File::options().write(true).open(&new)?;
            f.sync_all()?;
            std::fs::set_permissions(&new, old.permissions())
        })
        .and_then(|()| replace(&new, exe));
    if res.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    res
}

#[cfg(unix)]
fn replace(new: &Path, exe: &Path) -> std::io::Result<()> {
    std::fs::rename(new, exe)
}

// działający exe na Windows da się przemianować, ale nie nadpisać, więc stary odchodzi na bok jako .old
#[cfg(windows)]
fn replace(new: &Path, exe: &Path) -> std::io::Result<()> {
    let old = with_suffix(exe, "old");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old)?;
    std::fs::rename(new, exe).inspect_err(|_| {
        let _ = std::fs::rename(&old, exe);
    })
}

fn sh_quote(p: &Path) -> String {
    format!("'{}'", p.to_string_lossy().replace('\'', r"'\''"))
}

// stary .app wraca na miejsce, gdy nowy się nie przeniósł
fn swap_script(app: &Path, new: &Path, old: &Path) -> String {
    let [app, new, old] = [app, new, old].map(sh_quote);
    format!("rm -rf {old}; mv {app} {old} && {{ mv {new} {app} || {{ mv {old} {app}; exit 1; }}; }} && rm -rf {old}")
}

fn swap_app(app: &Path, package: &Path) -> Result<(), String> {
    let run = |c: &mut Command| match c.status() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("{c:?}: {s}")),
        Err(e) => Err(e.to_string()),
    };
    // rozpakowanie obok paczki, a nie w /Applications, gdzie bez hasła mogłoby nie być prawa zapisu
    let dir = package.with_file_name("app");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    run(Command::new("/usr/bin/tar")
        .args(["-xzf"])
        .arg(package)
        .args(["--strip-components", "1", "-C"])
        .arg(&dir))?;
    if !dir.join("Contents").is_dir() {
        return Err("no app in the package".into());
    }
    let script = swap_script(app, &dir, &package.with_file_name("previous.app"));
    if app.parent().is_some_and(writable) {
        return run(Command::new("/bin/sh").arg("-c").arg(&script));
    }
    let script = script.replace('\\', r"\\").replace('"', "\\\"");
    run(Command::new("/usr/bin/osascript").arg("-e").arg(format!(
        "do shell script \"{script}\" with administrator privileges"
    )))
}

// nowa wersja wystartowana przed wyjściem starej trafiłaby na blokadę jednej instancji i od razu się zamknęła
fn relaunch_after_exit(program: &Path) {
    #[cfg(windows)]
    let spawned = {
        // ścieżka idzie przez zmienną, bo cudzysłów ’ w nazwie folderu zamknąłby napis w skrypcie
        let script = format!(
            "Wait-Process -Id {} -ErrorAction SilentlyContinue; Start-Process -FilePath $env:ZENITH_RELAUNCH",
            std::process::id()
        );
        crate::remote::hidden_powershell()
            .arg(script)
            .env("ZENITH_RELAUNCH", program)
            .spawn()
    };
    #[cfg(unix)]
    let spawned = {
        let open = if cfg!(target_os = "macos") {
            "/usr/bin/open"
        } else {
            "exec"
        };
        Command::new("sh")
            .arg("-c")
            .arg(format!(
                r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; {open} "$2""#
            ))
            .arg("sh")
            .arg(std::process::id().to_string())
            .arg(program)
            .spawn()
    };
    if let Err(e) = spawned {
        crate::diag::warn(format!("[zenith] relaunch: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // prawdziwy podpis Zenith_4.10.2_x64-setup.exe z latest.json tego wydania
    const SIG_4102: &str = include_str!("../tests/fixtures/setup-4.10.2.sig");

    fn manifest(version: &str) -> Manifest {
        serde_json::from_value(serde_json::json!({
            "version": version,
            "pub_date": "2026-12-06T22:56:42.667Z",
            "platforms": { "windows-x86_64-nsis": { "url": "https://x/setup.exe", "signature": "s" } },
        }))
        .unwrap()
    }

    #[test]
    fn only_a_newer_build_for_this_install_is_offered() {
        let key = "windows-x86_64-nsis";
        let p = offer(manifest("5.0.1"), "5.0.0", key).unwrap();
        assert_eq!(p.published, Some(1_796_597_802));
        assert!(p.held_at(1_796_597_802 + HOLD_SECS - 1));
        assert!(!p.held_at(1_796_597_802 + HOLD_SECS));
        assert!(offer(manifest("5.0.0"), "5.0.0", key).is_none());
        assert!(offer(manifest("4.10.2"), "5.0.0", key).is_none());
        assert!(offer(manifest("5.0.0"), "5.0.0-rc.9", key).is_some());
        assert!(offer(manifest("5.0.1"), "5.0.0", "linux-x86_64-deb").is_none());
        let rc = offer(manifest("5.1.0-rc.1"), "5.0.0", key).unwrap();
        assert!(!rc.held_at(1_796_597_802), "a beta does not wait a day");
    }

    #[test]
    fn the_newer_of_the_two_channels_wins_and_one_silent_feed_is_not_enough() {
        let p = |v: &str| offer(manifest(v), "5.0.0", "windows-x86_64-nsis");
        let v = |r: Found| r.map(|p| p.map(|p| p.version));
        let some = |s: &str| Ok(Some(s.to_string()));
        assert_eq!(
            v(newest(Ok(p("5.0.1")), Ok(p("5.1.0-rc.1")))),
            some("5.1.0-rc.1")
        );
        assert_eq!(
            v(newest(Ok(p("5.1.0")), Ok(p("5.1.0-rc.1")))),
            some("5.1.0")
        );
        assert_eq!(v(newest(Err("x".into()), Ok(p("5.0.1")))), some("5.0.1"));
        assert_eq!(v(newest(Ok(None), Err("x".into()))), Err("x".into()));
        assert_eq!(v(newest(Ok(None), Ok(None))), Ok(None));
        let kept = |s: &str| finished(p(s)).map(|p| p.version);
        assert_eq!(kept("5.1.0-rc.1"), None);
        assert_eq!(kept("5.1.0").as_deref(), Some("5.1.0"));
    }

    #[test]
    fn keys_match_the_ones_in_latest_json() {
        let k = |kind, arch| key(kind, arch).unwrap_or_default();
        assert_eq!(k(Kind::Nsis, "x86_64"), "windows-x86_64-nsis");
        assert_eq!(k(Kind::Portable, "x86"), "windows-i686-portable");
        assert_eq!(k(Kind::Msi, "aarch64"), "windows-aarch64-msi");
        assert_eq!(k(Kind::AppImage, "x86_64"), "linux-x86_64-appimage");
        assert_eq!(k(Kind::Mac, "aarch64"), "darwin-aarch64");
        assert!(key(Kind::Managed, "x86_64").is_none());
    }

    #[test]
    fn a_32_bit_copy_moves_to_x64_only_where_it_can() {
        let x64 = Some("AMD64");
        assert_eq!(arch_for(Kind::Nsis, "x86", x64, false), "x86_64");
        assert_eq!(arch_for(Kind::Portable, "x86", x64, false), "x86_64");
        assert_eq!(arch_for(Kind::Nsis, "x86", x64, true), "x86");
        assert_eq!(arch_for(Kind::Msi, "x86", x64, false), "x86");
        assert_eq!(arch_for(Kind::Nsis, "x86", None, false), "x86");
        assert_eq!(arch_for(Kind::Nsis, "x86", Some("ARM64"), false), "x86");
        assert_eq!(arch_for(Kind::Nsis, "aarch64", x64, false), "aarch64");
    }

    #[test]
    fn a_signature_is_bound_to_its_version() {
        assert!(signature(SIG_4102, "4.10.2").is_ok());
        assert!(
            signature(SIG_4102, "5.0.1").is_err(),
            "an old package under a new number"
        );
        assert!(signature("x", "4.10.2").is_err());
        // cudzy plik z prawdziwym podpisem nie przejdzie
        let sig = signature(SIG_4102, "4.10.2").unwrap();
        let pk = PublicKey::from_base64(PUBKEY).unwrap();
        let mut v = pk.verify_stream(&sig).unwrap();
        v.update(b"something else");
        assert!(v.finalize().is_err());
    }

    #[tokio::test]
    #[ignore = "downloads a release"]
    async fn live_the_released_package_passes_the_signature() {
        use futures_util::StreamExt;
        let url = "https://github.com/tonieninja/zenith-player/releases/download/v4.10.2/Zenith_4.10.2_x64-setup.exe";
        let sig = signature(SIG_4102, "4.10.2").unwrap();
        let pk = PublicKey::from_base64(PUBKEY).unwrap();
        let mut v = pk.verify_stream(&sig).unwrap();
        let http = crate::player::client("ZenithPlayer", 300, true).unwrap();
        let mut body = http.get(url).send().await.unwrap().bytes_stream();
        while let Some(part) = body.next().await {
            v.update(&part.unwrap());
        }
        v.finalize().unwrap();
        let newer = find("4.0.0", false).await.unwrap();
        println!("{newer:?}");
    }

    #[test]
    fn the_package_type_comes_from_the_bundler_mark() {
        if cfg!(target_os = "macos") {
            let app = Path::new("/Applications/Zenith.app/Contents/MacOS/zenith-player");
            assert_eq!(kind_of("UNK", app), Kind::Mac);
            assert_eq!(
                kind_of("UNK", Path::new("/usr/local/bin/zenith")),
                Kind::Managed
            );
            return;
        }
        let exe = Path::new("zenith-player");
        assert_eq!(kind_of("NSS", exe), Kind::Nsis);
        assert_eq!(kind_of("APP", exe), Kind::AppImage);
        let bare = kind_of("UNK", exe);
        assert_eq!(bare == Kind::Portable, cfg!(windows));
    }

    #[test]
    fn the_installer_reopens_zenith_only_after_a_restart_for_the_update() {
        let quiet = installer_script(Kind::Nsis, 7, false);
        assert!(quiet.starts_with("Wait-Process -Id 7 ") && quiet.ends_with("'/S','/UPDATE'"));
        let back = installer_script(Kind::Nsis, 7, true);
        assert!(
            back.contains("'/S','/UPDATE','/R'; if ($p)") && back.contains("$env:ZENITH_RELAUNCH")
        );
        assert!(
            !quiet.contains("ZENITH_RELAUNCH"),
            "ciche zamknięcie nie otwiera programu"
        );
        assert!(!installer_script(Kind::Msi, 7, false).contains("AUTOLAUNCHAPP"));
    }

    #[test]
    fn a_failed_install_tells_why_after_the_next_start() {
        let why = |tried: &str| unfinished(tried, "5.0.1");
        assert_eq!(why(""), None);
        assert_eq!(
            why("5.0.1\n\n2\ndpkg: error"),
            None,
            "it is running already"
        );
        assert_eq!(why("5.0.2").as_deref(), Some(""));
        assert_eq!(
            why("5.0.2\nstaged update changed on disk").as_deref(),
            Some("staged update changed on disk")
        );
        assert_eq!(
            why("5.0.2\n126\nError").as_deref(),
            Some("the password window was closed")
        );
        let busy = "dpkg: error: dpkg frontend lock was locked by another process with pid 7";
        assert_eq!(
            why(&format!("5.0.2\n2\n{busy}\nNote: x\n")).as_deref(),
            Some(busy)
        );
        assert_eq!(why("5.0.2\n1\n\n").as_deref(), Some("1"));
    }

    /// Prawdziwy skrypt z podstawionym pkexec: powód zostaje w pliku, a Zenith wraca po obu wynikach.
    #[cfg(unix)]
    #[test]
    fn the_elevated_script_keeps_the_reason_and_always_reopens_zenith() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("zenith-pkexec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = |name: &str, body: &str| {
            let file = dir.join(name);
            std::fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
            file
        };
        let own = script("zenith", "touch \"$(dirname \"$0\")/back\"");
        let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap());
        for (body, want) in [
            ("echo unpacking; exit 0", None),
            (
                "echo 'dpkg: error: locked' >&2; exit 2",
                Some("dpkg: error: locked"),
            ),
        ] {
            script("pkexec", body);
            let tried = dir.join(TRIED);
            std::fs::write(&tried, "5.0.2").unwrap();
            // pid ponad limit jądra, czyli program już się skończył
            let ok = Command::new("sh")
                .args(["-c", ELEVATED, "sh", "99999999", "dpkg", "-i", "zenith.deb"])
                .args([&tried, &own])
                .env("PATH", &path)
                .status()
                .unwrap();
            assert!(ok.success());
            assert!(std::fs::remove_file(dir.join("back")).is_ok());
            let said = std::fs::read_to_string(&tried).unwrap();
            assert_eq!(
                unfinished(&said, "5.0.1")
                    .filter(|w| !w.is_empty())
                    .as_deref(),
                want
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn scoop_is_recognised_by_its_apps_and_shims_folders() {
        let root = std::env::temp_dir().join(format!("zenith-scoop5-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let exe = root.join("Apps/zenith/current/zenith-player.exe");
        assert!(!under_scoop(&exe));
        std::fs::create_dir_all(root.join("shims")).unwrap();
        assert!(under_scoop(&exe));
        assert!(!under_scoop(
            &root.join("Downloads/zenith/zenith-player.exe")
        ));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn swap_puts_the_new_file_in_place_and_a_changed_one_is_refused() {
        let dir = std::env::temp_dir().join(format!("zenith-swap5-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (exe, package) = (dir.join("Zenith_portable.exe"), dir.join("zenith.bin"));
        std::fs::write(&exe, b"old").unwrap();
        std::fs::write(&package, b"new").unwrap();
        let sha: [u8; 32] = Sha256::digest(b"new").into();
        assert!(verified(&package, &sha).is_ok());
        swap_exe(&exe, &package).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert!(!with_suffix(&exe, "new").exists());
        std::fs::write(&package, b"swapped").unwrap();
        assert!(verified(&package, &sha).is_err());
        // brak pliku źródłowego: nic nie może zostać w pół drogi
        let missing = dir.join("missing.exe");
        assert!(swap_exe(&missing, &package).is_err());
        assert!(!with_suffix(&missing, "new").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_mac_script_puts_the_old_app_back_when_the_move_fails() {
        let s = swap_script(Path::new("/A/It's.app"), Path::new("/n"), Path::new("/o"));
        assert!(s.contains(r"mv '/A/It'\''s.app' '/o' && "));
        assert!(s.contains(r"|| { mv '/o' '/A/It'\''s.app'; exit 1; }"));
    }
}
