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
    // shortcut: Edge pod Linuksem zgadnięty jako "chromium", sprawdzić na prawdziwej instalacji Edge
    #[cfg(not(target_os = "macos"))]
    let keys = ["chrome", "chromium", "brave", "chromium", "vivaldi"];
    names
        .iter()
        .zip(dirs)
        .zip(keys)
        .map(|((name, dir), keyring)| Chromium { name, dir, keyring })
        .collect()
}

#[cfg(windows)]
fn chromium_base() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

#[cfg(target_os = "macos")]
fn chromium_base() -> Option<PathBuf> {
    home().map(|h| h.join("Library/Application Support"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn chromium_base() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".config")))
}

#[cfg(unix)]
fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

fn firefox_roots() -> Vec<(&'static str, PathBuf)> {
    let mut out = Vec::new();
    #[cfg(windows)]
    if let Some(a) = std::env::var_os("APPDATA").map(PathBuf::from) {
        out.push(("Firefox", a.join("Mozilla/Firefox")));
        out.push(("LibreWolf", a.join("librewolf")));
    }
    #[cfg(target_os = "macos")]
    if let Some(h) = home() {
        out.push(("Firefox", h.join("Library/Application Support/Firefox")));
        out.push(("LibreWolf", h.join("Library/Application Support/librewolf")));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Some(h) = home() {
        out.push(("Firefox", h.join(".mozilla/firefox")));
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
    let Some(base) = chromium_base() else {
        return out;
    };
    for b in chromium_family() {
        let root = base.join(b.dir);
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
    out
}

/// Kopia bazy z dziennikiem w świeżym katalogu, bo przeglądarka trzyma oryginał otwarty.
struct DbCopy(PathBuf);

impl DbCopy {
    fn new(db: &Path) -> Result<(Self, PathBuf), ImportError> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("zenith-import-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(unreadable)?;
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

fn read_firefox(db: &Path) -> Result<Vec<RawCookie>, ImportError> {
    let (_copy, path) = DbCopy::new(db)?;
    let conn = rusqlite::Connection::open(&path).map_err(unreadable)?;
    let mut stmt = conn
        .prepare("SELECT name, value, host, path, isSecure, isHttpOnly FROM moz_cookies")
        .map_err(unreadable)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(RawCookie {
                name: r.get(0)?,
                value: r.get(1)?,
                host: r.get(2)?,
                path: r.get(3)?,
                secure: r.get::<_, i64>(4)? != 0,
                http_only: r.get::<_, i64>(5)? != 0,
            })
        })
        .map_err(unreadable)?;
    Ok(rows.flatten().filter(|c| wanted_host(&c.host)).collect())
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

#[derive(Debug, PartialEq)]
enum Plain {
    Value(Vec<u8>),
    AppBound,
}

fn decrypt_value(enc: &[u8], key: &Key) -> Result<Plain, ImportError> {
    if enc.starts_with(b"v20") {
        return Ok(Plain::AppBound);
    }
    let v11 = enc.starts_with(b"v11");
    if !enc.starts_with(b"v10") && !v11 {
        #[cfg(windows)]
        return crate::secret_store::unprotect(enc)
            .map(Plain::Value)
            .map_err(unreadable);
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
            Ok(Plain::Value(plain.to_vec()))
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
            Ok(Plain::Value(plain.to_vec()))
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
    let v11 = std::process::Command::new("secret-tool")
        .args(["lookup", "application", b.keyring])
        .output()
        .ok()
        .filter(|o| o.status.success() && !o.stdout.is_empty())
        .map(|o| pbkdf2_key(String::from_utf8_lossy(&o.stdout).trim().as_bytes(), 1));
    Ok(Key::Cbc {
        v10: pbkdf2_key(b"peanuts", 1),
        v11,
    })
}

fn read_chromium(profile: &Path, b: &Chromium, root: &Path) -> Result<Vec<RawCookie>, ImportError> {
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
    let key = if needs_key {
        Some(chromium_key(root, b)?)
    } else {
        None
    };
    let (mut out, mut app_bound) = (Vec::new(), 0usize);
    for (name, value, enc, host, path, secure, http_only) in rows {
        let value = if enc.is_empty() {
            value
        } else {
            let Some(key) = key.as_ref() else {
                app_bound += 1;
                continue;
            };
            match decrypt_value(&enc, key)? {
                Plain::AppBound => {
                    app_bound += 1;
                    continue;
                }
                Plain::Value(mut v) => {
                    if version >= 24 && v.len() >= 32 {
                        v.drain(..32);
                    }
                    match String::from_utf8(v) {
                        Ok(s) => s,
                        Err(_) => continue,
                    }
                }
            }
        };
        out.push(RawCookie {
            name,
            value,
            host,
            path,
            secure,
            http_only,
        });
    }
    if out.is_empty() && app_bound > 0 {
        return Err(ImportError::AppBound);
    }
    Ok(out)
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
        read_chromium(&dir, &b, root)?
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
pub async fn browser_import_session(app: tauri::AppHandle, path: String) -> Result<bool, String> {
    let cookies = tauri::async_runtime::spawn_blocking(move || read_profile(&path))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.code())?;
    let total = cookies.len();
    let app2 = app.clone();
    let ok = tauri::async_runtime::spawn_blocking(move || {
        crate::auth_store::import_cookies(&app2, cookies)
    })
    .await
    .map_err(|e| e.to_string())??;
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
        assert_eq!(
            decrypt_value(&enc, &Key::Gcm(k)).unwrap(),
            Plain::Value(b"secret-value".to_vec())
        );
        assert_eq!(
            decrypt_value(b"v20xxxx", &Key::Gcm(k)).unwrap(),
            Plain::AppBound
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
        assert_eq!(
            decrypt_value(&enc, &key).unwrap(),
            Plain::Value(b"another-value".to_vec())
        );
        let v11 = [b"v11".as_slice(), &ct].concat();
        assert_eq!(decrypt_value(&v11, &key), Err(ImportError::Keyring));
    }

    #[test]
    fn reads_firefox_cookies_from_a_copy() {
        let dir = std::env::temp_dir().join(format!("zenith-ff-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("cookies.sqlite");
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE moz_cookies (name TEXT, value TEXT, host TEXT, path TEXT, isSecure INTEGER, isHttpOnly INTEGER);
             INSERT INTO moz_cookies VALUES ('SAPISID','a','.youtube.com','/',1,0);
             INSERT INTO moz_cookies VALUES ('sid','b','.example.com','/',1,1);",
        )
        .unwrap();
        drop(conn);
        let got = read_firefox(&db).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(got.len(), 1);
        assert_eq!(
            (got[0].name.as_str(), got[0].host.as_str()),
            ("SAPISID", ".youtube.com")
        );
    }
}
