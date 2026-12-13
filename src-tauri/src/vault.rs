//! Klucz do plików z logowaniem w pęku kluczy systemu (Linux, macOS). W pęku leży tylko klucz, bo ciasteczka konta
//! są na to za duże. Na Windows szyfruje DPAPI, które i tak bierze klucz z konta użytkownika.
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};

pub type Key = [u8; 32];
/// None: system nie ma pęku kluczy. Err: ma, ale jest zablokowany albo nie odpowiada.
pub type Vault = Result<Option<Key>, String>;

/// Pęk jest, ale ten start go nie odczyta; pliki zostają nietknięte do następnego.
pub const LOCKED: &str = "keyring locked";
/// Plik zaszyfrowano kluczem z pęku, którego tu nie ma, np. po zmianie pulpitu.
pub const GONE: &str = "keyring missing";

fn cipher(key: &Key) -> Option<LessSafeKey> {
    Some(LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).ok()?))
}

pub fn seal(key: &Key, plain: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = [0u8; 12];
    getrandom::getrandom(&mut out).map_err(|e| e.to_string())?;
    let mut body = plain.to_vec();
    cipher(key)
        .and_then(|c| {
            let nonce = Nonce::assume_unique_for_key(out);
            c.seal_in_place_append_tag(nonce, Aad::empty(), &mut body)
                .ok()
        })
        .ok_or("encryption failed")?;
    Ok([&out[..], &body].concat())
}

pub fn open(key: &Key, sealed: &[u8]) -> Result<Vec<u8>, String> {
    let (nonce, body) = sealed.split_at_checked(12).ok_or("file cut short")?;
    let mut body = body.to_vec();
    let n = Nonce::try_assume_unique_for_key(nonce)
        .ok()
        .and_then(|nonce| {
            cipher(key)?
                .open_in_place(nonce, Aad::empty(), &mut body)
                .ok()
        })
        .map(|plain| plain.len())
        .ok_or("wrong key or damaged file")?;
    body.truncate(n);
    Ok(body)
}

#[cfg(not(windows))]
static KEY: std::sync::OnceLock<Vault> = std::sync::OnceLock::new();

/// Pierwsze wywołanie może pokazać pytanie systemu o odblokowanie, więc nie z wątku okna i najwyżej raz na start.
#[cfg(not(windows))]
pub fn key() -> Vault {
    if let Some(v) = KEY.get() {
        return v.clone();
    }
    let ask = || KEY.get_or_init(fetch).clone();
    // oczekiwanie na użytkownika nie może zająć wszystkich wątków tokio naraz
    let in_tokio = tokio::runtime::Handle::try_current()
        .is_ok_and(|h| h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread);
    if in_tokio {
        tokio::task::block_in_place(ask)
    } else {
        ask()
    }
}

#[cfg(windows)]
pub fn key() -> Vault {
    Ok(None)
}

/// Logowanie leży jawnie, bo pęku kluczy nie ma; o klucz nie pyta, więc przed pierwszym zapisem mówi, że nie.
pub fn missing() -> bool {
    #[cfg(windows)]
    return false;
    #[cfg(not(windows))]
    return matches!(KEY.get(), Some(Ok(None)));
}

#[cfg(not(windows))]
fn fetch() -> Vault {
    // test nie może zapisać niczego w prawdziwym pęku kluczy
    if cfg!(test) {
        return Ok(None);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(system::key()));
    let got = rx
        .recv_timeout(std::time::Duration::from_secs(120))
        .unwrap_or_else(|_| Err("no answer".into()));
    match got {
        Ok(None) => {
            crate::diag::warn("[zenith] no system keyring, sign-ins stay in 0600 files".into());
            Ok(None)
        }
        Ok(k) => Ok(k),
        Err(e) => {
            crate::diag::warn(format!("[zenith] system keyring: {e}"));
            Err(LOCKED.into())
        }
    }
}

#[cfg(any(not(windows), test))]
fn parse(hex: &[u8]) -> Result<Key, String> {
    let hex = std::str::from_utf8(hex).unwrap_or_default().trim();
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
        .collect::<Option<Vec<u8>>>()
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| "the keyring entry is not ours".to_string())
}

#[cfg(target_os = "linux")]
mod system {
    use super::{parse, Vault};
    use crate::keyring::{self, Found};

    const APP: &str = "com.zenithplayer.desktop";

    pub fn key() -> Vault {
        let Ok(bus) = zbus::blocking::Connection::session() else {
            return Ok(None);
        };
        let found = match keyring::lookup(&bus, APP) {
            Err(e) if keyring::absent(&e) => return Ok(None),
            r => r.map_err(|e| e.to_string())?,
        };
        match found {
            Found::Secret(s) => return parse(&s).map(Some),
            Found::Refused => return Err("not unlocked".into()),
            Found::Missing => {}
        }
        let new = crate::remote::random_hex(32).ok_or("no randomness")?;
        let kept = keyring::store(&bus, APP, "Zenith Safe Storage", new.as_bytes());
        match kept.map_err(|e| e.to_string())? {
            Some(Found::Secret(s)) => parse(&s).map(Some),
            Some(_) => Err("the new entry was not kept".into()),
            None => Ok(None),
        }
    }
}

// przez `security`, a nie API: wpis API należy do podpisu aplikacji, więc bez podpisu pytałby po każdej aktualizacji
#[cfg(target_os = "macos")]
mod system {
    use super::{parse, Vault};
    use std::io::Write;
    use std::process::{Command, Stdio};

    const TOOL: &str = "/usr/bin/security";
    const ENTRY: &str = "-a Zenith -s \"Zenith Safe Storage\"";

    fn find() -> Vault {
        let out = Command::new(TOOL)
            .args(["find-generic-password", "-w", "-a", "Zenith"])
            .args(["-s", "Zenith Safe Storage"])
            .output()
            .map_err(|e| e.to_string())?;
        match out.status.code() {
            Some(0) => parse(&out.stdout).map(Some),
            // errSecItemNotFound
            Some(44) => Ok(None),
            c => Err(format!("security ended with {c:?}")),
        }
    }

    pub fn key() -> Vault {
        if let Some(k) = find()? {
            return Ok(Some(k));
        }
        let new = crate::remote::random_hex(32).ok_or("no randomness")?;
        // wejściem, bo argumenty procesu widzi każdy program na komputerze
        let mut tool = Command::new(TOOL)
            .arg("-i")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        if let Some(mut to) = tool.stdin.take() {
            writeln!(to, "add-generic-password {ENTRY} -w {new}").map_err(|e| e.to_string())?;
        }
        tool.wait().map_err(|e| e.to_string())?;
        find()?
            .map(Some)
            .ok_or("the new entry was not kept".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_key_opens_an_untouched_file() {
        let (a, b) = ([1; 32], [2; 32]);
        let mut sealed = seal(&a, b"cookies").unwrap();
        assert!(!sealed.windows(7).any(|w| w == b"cookies"));
        assert_ne!(sealed, seal(&a, b"cookies").unwrap());
        assert_eq!(open(&a, &sealed).unwrap(), b"cookies");
        assert!(open(&b, &sealed).is_err());
        sealed[14] ^= 1;
        assert!(open(&a, &sealed).is_err());
        assert!(open(&a, b"short").is_err());
    }

    #[test]
    fn a_foreign_keyring_entry_is_not_taken_for_a_key() {
        assert_eq!(
            parse(format!("{}\n", "0f".repeat(32)).as_bytes()),
            Ok([15; 32])
        );
        for bad in ["", "0f", "zz", &"0f".repeat(33), &"żż".repeat(16)] {
            assert!(parse(bad.as_bytes()).is_err(), "{bad}");
        }
    }
}
