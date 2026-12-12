use std::fs;
use std::path::Path;

const MAGIC: &[u8] = b"ZDP1";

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
    let blob =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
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
    let plain =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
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
    let blob = protect(json.as_bytes())?;
    let _one = WRITING.lock().unwrap_or_else(|p| p.into_inner());
    let mut out = Vec::with_capacity(MAGIC.len() + blob.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&blob);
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
        f.write_all(&out).map_err(|e| e.to_string())?;
        let _ = f.sync_all();
    }
    lock_down(&tmp);
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(())
}

pub fn read_session(path: &Path) -> Result<(String, bool), String> {
    decode(fs::read(path).map_err(|e| e.to_string())?)
}

/// Brak pliku to None, a błąd dysku Err, żeby nikt nie zapisał pustych danych na prawdziwe.
/// Plik, którego nie da się odszyfrować ani sparsować, idzie na bok jako .unreadable.
pub fn load_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    let raw = match fs::read(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    match decode(raw).and_then(|(json, _)| serde_json::from_str(&json).map_err(|e| e.to_string())) {
        Ok(v) => Ok(Some(v)),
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

fn decode(raw: Vec<u8>) -> Result<(String, bool), String> {
    if raw.starts_with(MAGIC) {
        let plain = unprotect(&raw[MAGIC.len()..])?;
        let json = String::from_utf8(plain).map_err(|e| e.to_string())?;
        return Ok((json, false));
    }
    let json = String::from_utf8(raw).map_err(|e| e.to_string())?;
    Ok((json, true))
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
