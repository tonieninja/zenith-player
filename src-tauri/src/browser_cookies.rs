use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;

pub struct RawCookie {
    pub name: String,
    pub value: String,
    pub host: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct BrowserProfile {
    pub browser: String,
    pub profile: String,
    pub path: String,
    pub firefox: bool,
}

// kody błędów rozpoznaje interfejs i zamienia na zdanie w języku użytkownika
#[derive(Debug, PartialEq)]
pub enum ImportError {
    Locked,
    AppBound,
    NoGoogle,
    Keyring,
    Unreadable(String),
}

impl ImportError {
    pub fn code(&self) -> String {
        match self {
            Self::Locked => "locked".into(),
            Self::AppBound => "app_bound".into(),
            Self::NoGoogle => "no_google".into(),
            Self::Keyring => "keyring".into(),
            Self::Unreadable(e) => format!("unreadable: {e}"),
        }
    }
}

fn unreadable(e: impl std::fmt::Display) -> ImportError {
    ImportError::Unreadable(e.to_string())
}

/// Tylko konto Google: reszta ciasteczek z profilu nie opuszcza przeglądarki.
fn wanted_host(host: &str) -> bool {
    let h = host.trim_start_matches('.').to_ascii_lowercase();
    ["google.com", "youtube.com"]
        .iter()
        .any(|d| h == *d || h.ends_with(&format!(".{d}")))
}

struct Chromium {
    name: &'static str,
    dir: &'static str,
    #[cfg_attr(windows, allow(dead_code))]
    keyring: &'static str,
}

fn chromium_family() -> Vec<Chromium> {
    #[cfg(windows)]
    let dirs = [
        "Google/Chrome/User Data",
        "Microsoft/Edge/User Data",
        "BraveSoftware/Brave-Browser/User Data",
        "Chromium/User Data",
        "Vivaldi/User Data",
    ];
    #[cfg(target_os = "macos")]
    let dirs = [
        "Google/Chrome",
        "Microsoft Edge",
        "BraveSoftware/Brave-Browser",
        "Chromium",
        "Vivaldi",
    ];
    #[cfg(all(unix, not(target_os = "macos")))]
    let dirs = [
        "google-chrome",
        "microsoft-edge",
        "BraveSoftware/Brave-Browser",
        "chromium",
        "vivaldi",
    ];
    let names = ["Chrome", "Edge", "Brave", "Chromium", "Vivaldi"];
    // nazwa wpisu w Keychainie (macOS) i atrybut application w Secret Service (Linux)
    #[cfg(target_os = "macos")]
    let keys = [
        "Chrome Safe Storage",
        "Microsoft Edge Safe Storage",
        "Brave Safe Storage",
        "Chromium Safe Storage",
        "Vivaldi Safe Storage",
    ];
    // Edge i Vivaldi nie zmieniają nazwy z Chromium i Chrome; tak samo czyta je yt-dlp
    #[cfg(not(target_os = "macos"))]
    let keys = ["chrome", "chromium", "brave", "chromium", "chrome"];
    names
        .iter()
        .zip(dirs)
        .zip(keys)
        .map(|((name, dir), keyring)| Chromium { name, dir, keyring })
        .collect()
}

#[cfg(windows)]
fn chromium_roots(b: &Chromium) -> Vec<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    base.into_iter().map(|d| d.join(b.dir)).collect()
}

#[cfg(target_os = "macos")]
fn chromium_roots(b: &Chromium) -> Vec<PathBuf> {
    let base = home().map(|h| h.join("Library/Application Support"));
    base.into_iter().map(|d| d.join(b.dir)).collect()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn chromium_roots(b: &Chromium) -> Vec<PathBuf> {
    let Some(home) = home() else {
        return Vec::new();
    };
    let mut out = vec![config_dir(&home).join(b.dir)];
    out.extend(sandboxed_roots(&home, b.name, b.dir));
    out
}

// Flatpak i Snap dają przeglądarce własny katalog zamiast ~/.config
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn sandboxed_roots(home: &Path, name: &str, dir: &str) -> Vec<PathBuf> {
    let (flatpak, snap) = match name {
        "Chrome" => ("com.google.Chrome", None),
        "Edge" => ("com.microsoft.Edge", None),
        "Brave" => ("com.brave.Browser", Some("brave/current/.config")),
        "Chromium" => ("org.chromium.Chromium", Some("chromium/common")),
        _ => ("com.vivaldi.Vivaldi", None),
    };
    let flatpak = home.join(".var/app").join(flatpak).join("config");
    let snap = snap.map(|s| home.join("snap").join(s));
    std::iter::once(flatpak)
        .chain(snap)
        .map(|base| base.join(dir))
        .collect()
}

#[cfg(unix)]
fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn config_dir(home: &Path) -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from)
}

fn firefox_roots() -> Vec<(&'static str, PathBuf)> {
    let mut out = Vec::new();
    #[cfg(windows)]
    if let Some(a) = std::env::var_os("APPDATA").map(PathBuf::from) {
        out.push(("Firefox", a.join("Mozilla/Firefox")));
        out.push(("LibreWolf", a.join("librewolf")));
    }
    // aplikacje z Microsoft Store mają własny katalog danych zamiast %APPDATA%
    #[cfg(windows)]
    if let Some(l) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        for (name, package, dir) in [
            (
                "Firefox",
                "Mozilla.Firefox_n80bbvh6b1yt2",
                "Mozilla/Firefox",
            ),
            (
                "LibreWolf",
                "31856maltejur.LibreWolf_ssmwz6s360tct",
                "librewolf",
            ),
        ] {
            let data = l.join("Packages").join(package).join("LocalCache/Roaming");
            out.push((name, data.join(dir)));
        }
    }
    #[cfg(target_os = "macos")]
    if let Some(h) = home() {
        out.push(("Firefox", h.join("Library/Application Support/Firefox")));
        out.push(("LibreWolf", h.join("Library/Application Support/librewolf")));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Some(h) = home() {
        out.push(("Firefox", h.join(".mozilla/firefox")));
        // Firefox 147 i nowsze zakładają tu profile, gdy nie ma starego ~/.mozilla
        out.push(("Firefox", config_dir(&h).join("mozilla/firefox")));
        out.push(("Firefox", h.join("snap/firefox/common/.mozilla/firefox")));
        out.push((
            "Firefox",
            h.join(".var/app/org.mozilla.firefox/.mozilla/firefox"),
        ));
        out.push(("LibreWolf", h.join(".librewolf")));
    }
    out
}

/// Profile z profiles.ini: (nazwa, katalog).
fn parse_profiles_ini(text: &str, root: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let (mut name, mut path, mut relative, mut in_profile) = (None, None, true, false);
    let mut flush = |name: &mut Option<String>, path: &mut Option<String>, relative: bool| {
        if let Some(p) = path.take() {
            let dir = if relative {
                root.join(&p)
            } else {
                PathBuf::from(&p)
            };
            out.push((name.take().unwrap_or(p), dir));
        }
        name.take();
    };
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            if in_profile {
                flush(&mut name, &mut path, relative);
            }
            in_profile = line.starts_with("[Profile");
            relative = true;
            continue;
        }
        if !in_profile {
            continue;
        }
        if let Some(v) = line.strip_prefix("Name=") {
            name = Some(v.to_string());
        } else if let Some(v) = line.strip_prefix("Path=") {
            path = Some(v.to_string());
        } else if let Some(v) = line.strip_prefix("IsRelative=") {
            relative = v != "0";
        }
    }
    if in_profile {
        flush(&mut name, &mut path, relative);
    }
    out
}

/// Profile Chromium z Local State: (nazwa, katalog profilu).
fn parse_local_state(text: &str, root: &Path) -> Vec<(String, PathBuf)> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let Some(cache) = v.pointer("/profile/info_cache").and_then(|c| c.as_object()) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf)> = cache
        .iter()
        .map(|(dir, info)| {
            let name = info["name"].as_str().unwrap_or(dir).to_string();
            (name, root.join(dir))
        })
        .collect();
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

fn chromium_cookie_db(profile: &Path) -> Option<PathBuf> {
    [profile.join("Network/Cookies"), profile.join("Cookies")]
        .into_iter()
        .find(|p| p.is_file())
}

pub fn list_profiles() -> Vec<BrowserProfile> {
    let mut out = Vec::new();
    for (browser, root) in firefox_roots() {
        let Ok(text) = std::fs::read_to_string(root.join("profiles.ini")) else {
            continue;
        };
        for (profile, dir) in parse_profiles_ini(&text, &root) {
            if dir.join("cookies.sqlite").is_file() {
                out.push(BrowserProfile {
                    browser: browser.into(),
                    profile,
                    path: dir.to_string_lossy().into_owned(),
                    firefox: true,
                });
            }
        }
    }
    for b in chromium_family() {
        for root in chromium_roots(&b) {
            let Ok(text) = std::fs::read_to_string(root.join("Local State")) else {
                continue;
            };
            for (profile, dir) in parse_local_state(&text, &root) {
                if chromium_cookie_db(&dir).is_some() {
                    out.push(BrowserProfile {
                        browser: b.name.into(),
                        profile,
                        path: dir.to_string_lossy().into_owned(),
                        firefox: false,
                    });
                }
            }
        }
    }
    out
}

/// Kopia bazy z dziennikiem w świeżym katalogu, bo przeglądarka trzyma oryginał otwarty.
struct DbCopy(PathBuf);

const COPY_PREFIX: &str = "zenith-import-";

/// Kopie po awarii w trakcie importu; wołane przy starcie, gdy żaden import jeszcze nie trwa.
pub fn sweep_copies(temp: &Path) {
    for entry in std::fs::read_dir(temp).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(COPY_PREFIX) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

impl DbCopy {
    fn new(db: &Path) -> Result<(Self, PathBuf), ImportError> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("{COPY_PREFIX}{}-{nanos}", std::process::id()));
        #[cfg_attr(windows, allow(unused_mut))]
        let mut private = std::fs::DirBuilder::new();
        // baza ma ciasteczka ze wszystkich stron, a /tmp czytają też inni użytkownicy komputera
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut private, 0o700);
        private.create(&dir).map_err(unreadable)?;
        let copy = DbCopy(dir);
        let name = db.file_name().ok_or_else(|| unreadable("no file name"))?;
        let target = copy.0.join(name);
        std::fs::copy(db, &target).map_err(|e| {
            // 32 = ERROR_SHARING_VIOLATION: Chromium na Windows trzyma bazę na wyłączność, póki działa
            if e.raw_os_error() == Some(32) || e.kind() == std::io::ErrorKind::PermissionDenied {
                ImportError::Locked
            } else {
                unreadable(e)
            }
        })?;
        for suffix in ["-wal", "-journal"] {
            let mut side = db.as_os_str().to_owned();
            side.push(suffix);
            let side = PathBuf::from(side);
            if side.is_file() {
                let mut t = target.as_os_str().to_owned();
                t.push(suffix);
                let _ = std::fs::copy(&side, PathBuf::from(t));
            }
        }
        Ok((copy, target))
    }
}

impl Drop for DbCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn signed_in(cookies: &[RawCookie]) -> bool {
    cookies
        .iter()
        .any(|c| crate::auth_store::is_auth_marker(Some(&c.host), &c.name))
}

fn read_firefox(db: &Path) -> Result<Vec<RawCookie>, ImportError> {
    let (_copy, path) = DbCopy::new(db)?;
    let conn = rusqlite::Connection::open(&path).map_err(unreadable)?;
    // partitionKey mają ciasteczka ramek na cudzych stronach; expiry od schematu 16 jest w milisekundach
    let mut stmt = conn
        .prepare(
            "SELECT name, value, host, path, isSecure, isHttpOnly, originAttributes FROM moz_cookies
             WHERE originAttributes NOT LIKE '%partitionKey=%'
             AND expiry > unixepoch() * CASE WHEN expiry > 100000000000 THEN 1000 ELSE 1 END",
        )
        .map_err(unreadable)?;
    let rows = stmt
        .query_map([], |r| {
            let cookie = RawCookie {
                name: r.get(0)?,
                value: r.get(1)?,
                host: r.get(2)?,
                path: r.get(3)?,
                secure: r.get::<_, i64>(4)? != 0,
                http_only: r.get::<_, i64>(5)? != 0,
            };
            Ok((r.get::<_, String>(6)?, cookie))
        })
        .map_err(unreadable)?;
    // każdy kontener to osobne konto, więc sesja pochodzi z jednego: domyślnego albo pierwszego zalogowanego
    let mut jars: BTreeMap<String, Vec<RawCookie>> = BTreeMap::new();
    for (container, cookie) in rows.flatten() {
        if wanted_host(&cookie.host) {
            jars.entry(container).or_default().push(cookie);
        }
    }
    Ok(jars
        .into_values()
        .find(|jar| signed_in(jar))
        .unwrap_or_default())
}

enum Key {
    #[cfg_attr(not(windows), allow(dead_code))]
    Gcm([u8; 32]),
    #[cfg_attr(windows, allow(dead_code))]
    Cbc {
        v10: [u8; 16],
        v11: Option<[u8; 16]>,
    },
}

fn decrypt_value(enc: &[u8], key: &Key) -> Result<Vec<u8>, ImportError> {
    if enc.starts_with(b"v20") {
        return Err(ImportError::AppBound);
    }
    let v11 = enc.starts_with(b"v11");
    if !enc.starts_with(b"v10") && !v11 {
        #[cfg(windows)]
        return crate::secret_store::unprotect(enc).map_err(unreadable);
        #[cfg(not(windows))]
        return Err(unreadable("unknown cookie format"));
    }
    match key {
        Key::Gcm(k) => {
            use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
            if enc.len() < 15 + 16 {
                return Err(unreadable("short cookie"));
            }
            let nonce = Nonce::try_assume_unique_for_key(&enc[3..15]).map_err(unreadable)?;
            let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, k).map_err(unreadable)?);
            let mut buf = enc[15..].to_vec();
            let plain = key
                .open_in_place(nonce, Aad::empty(), &mut buf)
                .map_err(|_| unreadable("cookie did not decrypt"))?;
            Ok(plain.to_vec())
        }
        Key::Cbc { v10, v11: k11 } => {
            use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
            let k = if v11 {
                k11.as_ref().ok_or(ImportError::Keyring)?
            } else {
                v10
            };
            let mut buf = enc[3..].to_vec();
            let plain = cbc::Decryptor::<aes::Aes128>::new(k.into(), &[b' '; 16].into())
                .decrypt_padded_mut::<Pkcs7>(&mut buf)
                .map_err(|_| unreadable("cookie did not decrypt"))?;
            Ok(plain.to_vec())
        }
    }
}

#[cfg_attr(windows, allow(dead_code))]
fn pbkdf2_key(password: &[u8], iterations: u32) -> [u8; 16] {
    let mut out = [0u8; 16];
    let iterations = std::num::NonZeroU32::new(iterations).unwrap_or(std::num::NonZeroU32::MIN);
    ring::pbkdf2::derive(
        ring::pbkdf2::PBKDF2_HMAC_SHA1,
        iterations,
        b"saltysalt",
        password,
        &mut out,
    );
    out
}

#[cfg(windows)]
fn chromium_key(root: &Path, _b: &Chromium) -> Result<Key, ImportError> {
    use base64::Engine;
    let text = std::fs::read_to_string(root.join("Local State")).map_err(unreadable)?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(unreadable)?;
    let b64 = v
        .pointer("/os_crypt/encrypted_key")
        .and_then(|k| k.as_str())
        .ok_or_else(|| unreadable("no os_crypt key"))?;
    let raw = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(unreadable)?;
    let wrapped = raw
        .strip_prefix(b"DPAPI")
        .ok_or_else(|| unreadable("key is not DPAPI"))?;
    let key = crate::secret_store::unprotect(wrapped).map_err(unreadable)?;
    Ok(Key::Gcm(
        key.try_into().map_err(|_| unreadable("key length"))?,
    ))
}

// macOS pokaże pytanie o dostęp do pęku kluczy; odmowa to zwykły błąd, nie obchodzimy go
#[cfg(target_os = "macos")]
fn chromium_key(_root: &Path, b: &Chromium) -> Result<Key, ImportError> {
    let out = std::process::Command::new("security")
        .args(["find-generic-password", "-w", "-s", b.keyring])
        .output()
        .map_err(|_| ImportError::Keyring)?;
    if !out.status.success() {
        return Err(ImportError::Keyring);
    }
    let pass = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok(Key::Cbc {
        v10: pbkdf2_key(pass.as_bytes(), 1003),
        v11: None,
    })
}

// v10 to stałe hasło Chromium bez pęku kluczy; v11 wymaga hasła z Secret Service
#[cfg(all(unix, not(target_os = "macos")))]
fn chromium_key(_root: &Path, b: &Chromium) -> Result<Key, ImportError> {
    let password = match zbus::blocking::Connection::session()
        .and_then(|bus| crate::keyring::lookup(&bus, b.keyring))
    {
        Ok(crate::keyring::Found::Secret(p)) => Some(p),
        Ok(_) => None,
        Err(e) => {
            crate::diag::log(format!("[zenith] browser import: no keyring: {e}"));
            None
        }
    };
    let v11 = password.map(|p| pbkdf2_key(&p, 1));
    Ok(Key::Cbc {
        v10: pbkdf2_key(b"peanuts", 1),
        v11,
    })
}

fn read_chromium(
    profile: &Path,
    load_key: impl FnOnce() -> Result<Key, ImportError>,
) -> Result<Vec<RawCookie>, ImportError> {
    let db = chromium_cookie_db(profile).ok_or_else(|| unreadable("no cookie database"))?;
    let (_copy, path) = DbCopy::new(&db)?;
    let conn = rusqlite::Connection::open(&path).map_err(unreadable)?;
    // od wersji 24 bazy odszyfrowana wartość zaczyna się od 32 bajtów SHA-256 domeny
    let version: i64 = conn
        .query_row("SELECT value FROM meta WHERE key = 'version'", [], |r| {
            r.get::<_, String>(0)
        })
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut stmt = conn
        .prepare(
            "SELECT name, value, encrypted_value, host_key, path, is_secure, is_httponly FROM cookies",
        )
        .map_err(unreadable)?;
    type Row = (String, String, Vec<u8>, String, String, bool, bool);
    let rows: Vec<Row> = stmt
        .query_map([], |r| -> rusqlite::Result<Row> {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get::<_, i64>(5)? != 0,
                r.get::<_, i64>(6)? != 0,
            ))
        })
        .map_err(unreadable)?
        .flatten()
        .filter(|r| wanted_host(&r.3))
        .collect();
    let needs_key = rows
        .iter()
        .any(|r| !r.2.is_empty() && !r.2.starts_with(b"v20"));
    let key = if needs_key { Some(load_key()?) } else { None };
    let plain = |enc: &[u8], value: String| {
        if enc.is_empty() {
            return Ok(value);
        }
        let mut v = decrypt_value(enc, key.as_ref().ok_or(ImportError::AppBound)?)?;
        if version >= 24 && v.len() >= 32 {
            v.drain(..32);
        }
        String::from_utf8(v).map_err(unreadable)
    };
    let (mut out, mut skipped, mut why) = (Vec::new(), 0, None);
    for (name, value, enc, host, path, secure, http_only) in rows {
        match plain(&enc, value) {
            Ok(value) => out.push(RawCookie {
                name,
                value,
                host,
                path,
                secure,
                http_only,
            }),
            Err(e) => {
                skipped += 1;
                if why.is_none() || crate::auth_store::is_auth_marker(Some(&host), &name) {
                    why = Some(e);
                }
            }
        }
    }
    if skipped > 0 {
        crate::diag::log(format!(
            "[zenith] browser import: {skipped} cookies did not decrypt"
        ));
    }
    // pojedyncze złe ciasteczko nie szkodzi; bez ciasteczka logowania liczy się powód, dla którego go brak
    match why {
        Some(e) if !signed_in(&out) => Err(e),
        _ => Ok(out),
    }
}

/// Czyta ciasteczka Google wskazanego profilu; ścieżka musi pochodzić z list_profiles.
pub fn read_profile(path: &str) -> Result<Vec<RawCookie>, ImportError> {
    let profile = list_profiles()
        .into_iter()
        .find(|p| p.path == path)
        .ok_or_else(|| unreadable("unknown profile"))?;
    let dir = PathBuf::from(&profile.path);
    let cookies = if profile.firefox {
        read_firefox(&dir.join("cookies.sqlite"))?
    } else {
        let b = chromium_family()
            .into_iter()
            .find(|b| b.name == profile.browser)
            .ok_or_else(|| unreadable("unknown browser"))?;
        let root = dir.parent().ok_or_else(|| unreadable("no browser root"))?;
        read_chromium(&dir, || chromium_key(root, &b))?
    };
    if cookies.is_empty() {
        return Err(ImportError::NoGoogle);
    }
    Ok(cookies)
}

#[tauri::command]
pub async fn browser_profiles() -> Vec<BrowserProfile> {
    tauri::async_runtime::spawn_blocking(list_profiles)
        .await
        .unwrap_or_default()
}

#[tauri::command]
pub async fn browser_import_session(path: String) -> Result<bool, String> {
    let cookies = tauri::async_runtime::spawn_blocking(move || read_profile(&path))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.code())?;
    let total = cookies.len();
    let ok = crate::auth_store::import_cookies(cookies)?;
    crate::diag::log(format!(
        "[zenith] browser import: {total} google cookies, signed in: {ok}"
    ));
    Ok(ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_google_hosts() {
        assert!(wanted_host(".youtube.com"));
        assert!(wanted_host("accounts.google.com"));
        assert!(!wanted_host("notgoogle.com"));
        assert!(!wanted_host("google.com.evil.net"));
    }

    #[test]
    fn reads_profiles_ini() {
        let ini = "[General]\nStartWithLastProfile=1\n\n[Profile1]\nName=work\nIsRelative=0\nPath=/abs/work\n\n[Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/abc.default-release\n\n[Install4F96D1932A9F858E]\nDefault=Profiles/abc.default-release\n";
        let root = Path::new("/root");
        let got = parse_profiles_ini(ini, root);
        assert_eq!(
            got,
            vec![
                ("work".to_string(), PathBuf::from("/abs/work")),
                (
                    "default-release".to_string(),
                    root.join("Profiles/abc.default-release")
                ),
            ]
        );
    }

    #[test]
    fn reads_local_state_profile_names() {
        let ls = r#"{"profile":{"info_cache":{"Profile 1":{"name":"Praca"},"Default":{"name":"Osoba 1"}}}}"#;
        let root = Path::new("/ud");
        assert_eq!(
            parse_local_state(ls, root),
            vec![
                ("Osoba 1".to_string(), root.join("Default")),
                ("Praca".to_string(), root.join("Profile 1")),
            ]
        );
    }

    #[test]
    fn decrypts_gcm_cookie_and_reports_app_bound() {
        use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
        let k = [7u8; 32];
        let nonce = [3u8; 12];
        let mut buf = b"secret-value".to_vec();
        LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &k).unwrap())
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut buf)
            .unwrap();
        let enc = [b"v10".as_slice(), &nonce, &buf].concat();
        assert_eq!(decrypt_value(&enc, &Key::Gcm(k)).unwrap(), b"secret-value");
        assert_eq!(
            decrypt_value(b"v20xxxx", &Key::Gcm(k)),
            Err(ImportError::AppBound)
        );
    }

    #[test]
    fn decrypts_cbc_cookie_with_peanuts_key() {
        use aes::cipher::{block_padding::Pkcs7, BlockEncryptMut, KeyIvInit};
        let k = pbkdf2_key(b"peanuts", 1);
        let ct = cbc::Encryptor::<aes::Aes128>::new(&k.into(), &[b' '; 16].into())
            .encrypt_padded_vec_mut::<Pkcs7>(b"another-value");
        let enc = [b"v10".as_slice(), &ct].concat();
        let key = Key::Cbc { v10: k, v11: None };
        assert_eq!(decrypt_value(&enc, &key).unwrap(), b"another-value");
        let v11 = [b"v11".as_slice(), &ct].concat();
        assert_eq!(decrypt_value(&v11, &key), Err(ImportError::Keyring));
    }

    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("zenith-{name}-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    // (nazwa, wartość, host, originAttributes, expiry względem teraz w sekundach)
    fn firefox(name: &str, ms: bool, rows: &[(&str, &str, &str, &str, i64)]) -> Vec<String> {
        let dir = test_dir(name);
        let db = dir.join("cookies.sqlite");
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE moz_cookies (name TEXT, value TEXT, host TEXT, path TEXT, isSecure INTEGER,
             isHttpOnly INTEGER, originAttributes TEXT NOT NULL DEFAULT '', expiry INTEGER)",
        )
        .unwrap();
        for (name, value, host, attrs, left) in rows {
            conn.execute(
                "INSERT INTO moz_cookies VALUES (?1, ?2, ?3, '/', 1, 0, ?4, (unixepoch() + ?5) * ?6)",
                rusqlite::params![name, value, host, attrs, left, if ms { 1000 } else { 1 }],
            )
            .unwrap();
        }
        drop(conn);
        let got = read_firefox(&db).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        got.into_iter().map(|c| c.value).collect()
    }

    const YT: &str = ".youtube.com";

    #[test]
    fn firefox_session_comes_from_one_container() {
        let work = "^userContextId=2";
        let rows = [
            ("SAPISID", "work", YT, work, 60),
            ("SAPISID", "own", YT, "", 60),
            ("__Secure-1PSID", "work-psid", YT, work, 60),
            ("__Secure-1PSID", "own-psid", YT, "", 60),
            ("sid", "other-site", ".example.com", "", 60),
        ];
        assert_eq!(firefox("ff-default", false, &rows), ["own", "own-psid"]);
        // w domyślnym kontenerze nikt nie jest zalogowany
        let rows = [
            ("PREF", "guest", YT, "", 60),
            ("SAPISID", "work", YT, work, 60),
            (
                "SAPISID",
                "frame",
                YT,
                "^partitionKey=%28https%2Cexample.com%29",
                60,
            ),
        ];
        assert_eq!(firefox("ff-container", false, &rows), ["work"]);
    }

    #[test]
    fn firefox_skips_expired_cookies_in_both_units() {
        let rows = [
            ("SAPISID", "live", YT, "", 60),
            ("SID", "expired", YT, "", -60),
        ];
        assert_eq!(firefox("ff-seconds", false, &rows), ["live"]);
        assert_eq!(firefox("ff-millis", true, &rows), ["live"]);
        let expired = [("SAPISID", "expired", YT, "", -60)];
        assert!(firefox("ff-expired", true, &expired).is_empty());
    }

    fn chromium(name: &str, rows: &[(&str, &str, &[u8])]) -> Result<Vec<String>, ImportError> {
        let dir = test_dir(name);
        let conn = rusqlite::Connection::open(dir.join("Cookies")).unwrap();
        conn.execute_batch(
            "CREATE TABLE cookies (name TEXT, value TEXT, encrypted_value BLOB, host_key TEXT,
             path TEXT, is_secure INTEGER, is_httponly INTEGER)",
        )
        .unwrap();
        for (name, value, enc) in rows {
            conn.execute(
                "INSERT INTO cookies VALUES (?1, ?2, ?3, '.youtube.com', '/', 1, 0)",
                rusqlite::params![name, value, enc],
            )
            .unwrap();
        }
        drop(conn);
        let key = Key::Cbc {
            v10: pbkdf2_key(b"peanuts", 1),
            v11: None,
        };
        let got = read_chromium(&dir, || Ok(key));
        let _ = std::fs::remove_dir_all(&dir);
        got.map(|c| c.into_iter().map(|c| c.value).collect())
    }

    #[test]
    fn one_bad_cookie_does_not_stop_the_import() {
        let ok = ("SAPISID", "plain", &b""[..]);
        let got = chromium("cr-one-bad", &[("NID", "", b"v10garbage"), ok]);
        assert_eq!(got.unwrap(), ["plain"]);
    }

    #[test]
    fn a_missing_login_reports_why_its_cookie_failed() {
        let pref = ("PREF", "plain", &b""[..]);
        let odd = ("NID", "", &b"v10garbage"[..]);
        let got = chromium("cr-keyring", &[odd, ("SAPISID", "", b"v11secret"), pref]);
        assert_eq!(got, Err(ImportError::Keyring));
        let got = chromium("cr-bound", &[("SAPISID", "", b"v20secret"), odd, pref]);
        assert_eq!(got, Err(ImportError::AppBound));
        assert_eq!(chromium("cr-guest", &[pref]).unwrap(), ["plain"]);
    }

    #[test]
    fn sweeps_copies_left_by_a_crash() {
        let dir = test_dir("sweep");
        let left = dir.join("zenith-import-1-2");
        std::fs::create_dir(&left).unwrap();
        std::fs::write(left.join("Cookies"), "x").unwrap();
        std::fs::write(dir.join("other.txt"), "x").unwrap();
        sweep_copies(&dir);
        assert!(!left.exists());
        assert!(dir.join("other.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_copy_is_private_and_goes_away() {
        let dir = test_dir("copy");
        std::fs::write(dir.join("Cookies"), "x").unwrap();
        let (copy, path) = DbCopy::new(&dir.join("Cookies")).unwrap();
        let private = path.parent().unwrap().to_path_buf();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&private).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        drop(copy);
        assert!(!private.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_flatpak_and_snap_profiles() {
        let home = Path::new("/h");
        assert_eq!(
            sandboxed_roots(home, "Chrome", "google-chrome"),
            [home.join(".var/app/com.google.Chrome/config/google-chrome")]
        );
        assert_eq!(
            sandboxed_roots(home, "Chromium", "chromium"),
            [
                home.join(".var/app/org.chromium.Chromium/config/chromium"),
                home.join("snap/chromium/common/chromium"),
            ]
        );
    }
}
