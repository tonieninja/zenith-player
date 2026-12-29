use std::fs;
use std::path::Path;

use crate::vault::{self, Vault};

/// Na Windows DPAPI; poza nim treść jawna, tak było do 4.11 i tak zostaje bez pęku kluczy.
const MAGIC: &[u8] = b"ZDP1";
/// AES-256-GCM z kluczem z pęku kluczy systemu.
const SEALED: &[u8] = b"ZKV1";

#[cfg(windows)]
fn protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(plain.len()).map_err(|_| "session too large")?,
        pbData: plain.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    // SAFETY: input opisuje żywy plain o cbData bajtach, którego DPAPI nie zapisuje, a output przyjmie bufor systemu
    let ok = unsafe {
        CryptProtectData(
            &input,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if ok == 0 {
        return Err("CryptProtectData failed".into());
    }
    // SAFETY: po sukcesie pbData wskazuje niezerowy bufor systemu o cbData bajtach, bo szyfrogram nigdy nie jest pusty
    let blob =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    // SAFETY: bufor przydzielił DPAPI przez LocalAlloc, kopia już powstała, a zwalniamy go raz
    unsafe {
        let _ = LocalFree(output.pbData as _);
    }
    Ok(blob)
}

#[cfg(windows)]
pub(crate) fn unprotect(blob: &[u8]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(blob.len()).map_err(|_| "session too large")?,
        pbData: blob.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    // SAFETY: input opisuje żywy blob o cbData bajtach, którego DPAPI nie zapisuje, a output przyjmie bufor systemu
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if ok == 0 {
        return Err("CryptUnprotectData failed".into());
    }
    // pusta treść może wrócić z pustym wskaźnikiem, a slice z null to UB
    let plain = if output.pbData.is_null() || output.cbData == 0 {
        Vec::new()
    } else {
        // SAFETY: po sukcesie niepusty pbData wskazuje bufor systemu o cbData bajtach
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec()
    };
    // SAFETY: bufor przydzielił DPAPI przez LocalAlloc, kopia już powstała, a zwalniamy go raz
    unsafe {
        let _ = LocalFree(output.pbData as _);
    }
    Ok(plain)
}

#[cfg(not(windows))]
fn protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    Ok(plain.to_vec())
}

#[cfg(not(windows))]
fn unprotect(blob: &[u8]) -> Result<Vec<u8>, String> {
    Ok(blob.to_vec())
}

/// Plik zaszyfrowany kontem Windows; na innym komputerze albo koncie się nie otworzy.
pub(crate) fn is_sealed(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; MAGIC.len()];
    let read = fs::File::open(path).and_then(|mut f| f.read_exact(&mut head));
    read.is_ok() && head == MAGIC
}

fn lock_down(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    let _ = path;
}

// dwa odświeżenia tokenu naraz pisałyby ten sam plik .json.tmp i jedno przemianowałoby połowę drugiego
static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn write_session(path: &Path, json: &str) -> Result<(), String> {
    let out = encode(json, (!cfg!(windows)).then(vault::key))?;
    let _one = WRITING.lock().unwrap_or_else(|p| p.into_inner());
    write(path, &out)
}

/// Dane, o które nie warto pytać pęku kluczy: gość nie ma czego chronić, a zobaczyłby okno z hasłem.
pub fn write_private(path: &Path, json: &str) -> Result<(), String> {
    let out = encode(json, (!cfg!(windows)).then_some(Ok(None)))?;
    let _one = WRITING.lock().unwrap_or_else(|p| p.into_inner());
    write(path, &out)
}

/// `vault` None to Windows, gdzie szyfruje DPAPI.
fn encode(json: &str, vault: Option<Vault>) -> Result<Vec<u8>, String> {
    Ok(match vault.transpose()?.flatten() {
        Some(key) => [SEALED, &vault::seal(&key, json.as_bytes())?].concat(),
        None => [MAGIC, &protect(json.as_bytes())?].concat(),
    })
}

fn write(path: &Path, out: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("json.tmp");
    {
        use std::io::Write;
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp).map_err(|e| e.to_string())?;
        f.write_all(out).map_err(|e| e.to_string())?;
        let _ = f.sync_all();
    }
    lock_down(&tmp);
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(())
}

/// Treść i to, czy plik był jeszcze gołym JSON-em sprzed szyfrowania.
pub fn read_session(path: &Path) -> Result<(String, bool), String> {
    content(path, &fs::read(path).map_err(|e| e.to_string())?)
}

fn content(path: &Path, raw: &[u8]) -> Result<(String, bool), String> {
    let out = decode(raw, vault::key)?;
    if !cfg!(windows) && raw.starts_with(MAGIC) {
        upgrade(path, raw, &out.0, vault::key());
    }
    Ok(out)
}

/// Jak `read_session`, ale jawnego pliku nie przenosi pod klucz, więc o pęk nie pyta.
pub fn read_private(path: &Path) -> Result<(String, bool), String> {
    decode(&fs::read(path).map_err(|e| e.to_string())?, vault::key)
}

// pod blokadą i tylko, gdy plik się nie zmienił, żeby nie cofnąć nowszego zapisu
fn upgrade(path: &Path, seen: &[u8], json: &str, vault: Vault) {
    if !matches!(vault, Ok(Some(_))) {
        return;
    }
    let _one = WRITING.lock().unwrap_or_else(|p| p.into_inner());
    if fs::read(path).is_ok_and(|now| now == seen) {
        let done = encode(json, Some(vault)).and_then(|out| write(path, &out));
        if let Err(e) = done {
            crate::diag::warn(format!("[zenith] {} not encrypted: {e}", path.display()));
        }
    }
}

/// Zamknięty albo nieobecny pęk kluczy to nie zepsuty plik; takiego nie wolno kasować.
pub fn no_key(e: &str) -> bool {
    e == vault::LOCKED || e == vault::GONE
}

/// Brak pliku to None, a błąd dysku Err, żeby nikt nie zapisał pustych danych na prawdziwe.
/// Plik, którego nie da się odszyfrować ani sparsować, idzie na bok jako .unreadable.
pub fn load_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    let raw = match fs::read(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let json = content(path, &raw).map(|(json, _)| json);
    match json.and_then(|json| serde_json::from_str(&json).map_err(|e| e.to_string())) {
        Ok(v) => Ok(Some(v)),
        Err(e) if e == vault::LOCKED => Err(e),
        Err(e) => {
            fs::rename(path, path.with_extension("unreadable")).map_err(|e| e.to_string())?;
            crate::diag::warn(format!(
                "[zenith] {} unreadable, set aside: {e}",
                path.display()
            ));
            Ok(None)
        }
    }
}

fn decode(raw: &[u8], key: impl FnOnce() -> Vault) -> Result<(String, bool), String> {
    let (plain, legacy) = if let Some(sealed) = raw.strip_prefix(SEALED) {
        (vault::open(&key()?.ok_or(vault::GONE)?, sealed)?, false)
    } else if let Some(blob) = raw.strip_prefix(MAGIC) {
        (unprotect(blob)?, false)
    } else {
        (raw.to_vec(), true)
    };
    let json = String::from_utf8(plain).map_err(|e| e.to_string())?;
    Ok((json, legacy))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_json_keeps_data_it_cannot_read_now() {
        let dir = std::env::temp_dir().join(format!("zenith-loadjson-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("accounts.json");
        assert_eq!(load_json::<Vec<u8>>(&path), Ok(None));
        write_session(&path, "[1,2]").unwrap();
        assert_eq!(load_json::<Vec<u8>>(&path), Ok(Some(vec![1, 2])));
        let busy = dir.join("busy.json");
        fs::create_dir_all(&busy).unwrap();
        assert!(load_json::<Vec<u8>>(&busy).is_err());
        assert!(busy.is_dir());
        fs::write(&path, "not json").unwrap();
        assert_eq!(load_json::<Vec<u8>>(&path), Ok(None));
        assert!(!path.exists());
        assert_eq!(
            fs::read_to_string(dir.join("accounts.unreadable")).unwrap(),
            "not json"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_plain_file_moves_under_the_keyring_key_once() {
        let dir = std::env::temp_dir().join(format!("zenith-vault-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ytm_session.json");
        let key = [7; 32];
        let old = encode("[1]", Some(Ok(None))).unwrap();
        fs::write(&path, &old).unwrap();
        upgrade(&path, &old, "[1]", Ok(None));
        upgrade(&path, &old, "[1]", Err(vault::LOCKED.into()));
        assert_eq!(fs::read(&path).unwrap(), old);
        upgrade(&path, b"older", "[0]", Ok(Some(key)));
        assert_eq!(fs::read(&path).unwrap(), old);
        upgrade(&path, &old, "[1]", Ok(Some(key)));
        let sealed = fs::read(&path).unwrap();
        assert!(sealed.starts_with(SEALED));
        assert_eq!(decode(&sealed, || Ok(Some(key))), Ok(("[1]".into(), false)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_closed_keyring_neither_loses_nor_exposes_a_session() {
        let locked = || Err(vault::LOCKED.to_string());
        assert_eq!(
            encode("[1]", Some(locked())),
            Err(vault::LOCKED.to_string())
        );
        let sealed = encode("[1]", Some(Ok(Some([7; 32])))).unwrap();
        for (vault, says) in [(locked(), vault::LOCKED), (Ok(None), vault::GONE)] {
            let e = decode(&sealed, || vault).unwrap_err();
            assert_eq!(e, says);
            assert!(no_key(&e));
        }
        let wrong = decode(&sealed, || Ok(Some([8; 32]))).unwrap_err();
        assert!(!no_key(&wrong));
    }

    #[test]
    fn parallel_writes_leave_one_whole_session() {
        let dir = std::env::temp_dir().join(format!("zenith-secret-race-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("musixmatch.json");
        let writers: Vec<_> = (0..8)
            .map(|i| {
                let path = path.clone();
                std::thread::spawn(move || {
                    let body = format!("{{\"token\":\"{}\"}}", "x".repeat(2000 + i));
                    (0..20).all(|_| write_session(&path, &body).is_ok())
                })
            })
            .collect();
        assert!(writers.into_iter().all(|w| w.join().unwrap()));
        let (json, _) = read_session(&path).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(v["token"].as_str().unwrap().len() >= 2000);
        assert!(!path.with_extension("json.tmp").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_roundtrip_and_legacy() {
        let dir = std::env::temp_dir().join(format!("zenith-secret-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ytm_session.json");
        write_session(&path, "[{\"a\":1}]").unwrap();
        let (json, legacy) = read_session(&path).unwrap();
        assert_eq!(json, "[{\"a\":1}]");
        assert!(!legacy);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        assert!(!path.with_extension("json.tmp").exists());
        fs::write(&path, "[]").unwrap();
        let (json, legacy) = read_session(&path).unwrap();
        assert_eq!(json, "[]");
        assert!(legacy);
        let _ = fs::remove_dir_all(&dir);
    }
}
