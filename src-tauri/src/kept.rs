//! Kopie biblioteki i otwieranych list na dysku, żeby dały się otworzyć bez sieci.
use serde_json::Value;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

const MAX_FILES: usize = 600;
const MAX_BYTES: u64 = 40 << 20;

fn dir() -> Option<PathBuf> {
    Some(crate::host::data_dir().ok()?.join("pages"))
}

// konto w kluczu, bo po przełączeniu lista o tym samym id ma inną zawartość
fn file(name: &str) -> Option<PathBuf> {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (
        crate::stream::login_tag(),
        crate::innertube::native_lang(),
        name,
    )
        .hash(&mut h);
    Some(dir()?.join(format!("{:016x}.json", h.finish())))
}

/// Miejsce kopii na dysku, liczone przed zapytaniem: po zmianie konta odpowiedź starego nie trafi pod nowe.
pub struct Place(Option<PathBuf>);

pub fn place(name: &str) -> Place {
    Place(file(name))
}

/// Zapis w tle; sesja prywatna i logowanie bez zapamiętania nie zostawiają nic na dysku.
pub fn save(to: &Place, v: &Value) {
    let forget = crate::prefs::value("zenith_remember_login").as_deref() == Some("0");
    if forget || crate::private_session() {
        return;
    }
    let (Some(to), v) = (to.0.clone(), v.clone()) else {
        return;
    };
    crate::rt::spawn_blocking(move || {
        let Some(dir) = to.parent() else { return };
        let done = std::fs::create_dir_all(dir)
            .and_then(|()| crate::fsx::write_atomic(&to, v.to_string()));
        if let Err(e) = done {
            crate::diag::warn(format!("[kept] {e}"));
        }
        evict(dir, MAX_FILES, MAX_BYTES);
    });
}

pub fn has(name: &str) -> bool {
    file(name).is_some_and(|f| f.exists())
}

pub async fn load(name: &str) -> Option<Value> {
    read(file(name)).await
}

async fn read(from: Option<PathBuf>) -> Option<Value> {
    let from = from?;
    let read = move || serde_json::from_slice(&std::fs::read(from).ok()?).ok();
    crate::rt::spawn_blocking(read).await.ok()?
}

/// Odpowiedź z sieci, a gdy jej nie ma, ostatnia zapisana; drugie pole mówi, że to kopia.
pub async fn or_last(
    to: &Place,
    got: Result<Value, String>,
    whole: impl Fn(&Value) -> bool,
) -> (Result<Value, String>, bool) {
    if let Ok(v) = &got {
        if whole(v) {
            save(to, v);
            return (got, false);
        }
        // pusta albo ucięta odpowiedź przy działającej sieci jest prawdziwa
        if v["status"] != "failed" {
            return (got, false);
        }
    }
    match read(to.0.clone()).await {
        Some(v) => (Ok(v), true),
        None => (got, false),
    }
}

pub fn forget(name: &str) {
    if let Some(f) = file(name) {
        let _ = std::fs::remove_file(f);
    }
}

pub fn forget_all() {
    if let Some(d) = dir() {
        let _ = std::fs::remove_dir_all(d);
    }
}

fn evict(dir: &Path, files: usize, bytes: u64) {
    let mut all: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((m.modified().ok()?, m.len(), e.path()))
        })
        .collect();
    all.sort_by_key(|f| std::cmp::Reverse(f.0));
    let mut sum = 0;
    for (i, (_, len, path)) in all.into_iter().enumerate() {
        sum += len;
        if i >= files || sum > bytes {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn the_oldest_pages_go_first() {
        let dir = std::env::temp_dir().join(format!("zenith-kept-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..5u64 {
            let f = std::fs::File::create(dir.join(format!("{i}.json"))).unwrap();
            f.set_len(10).unwrap();
            f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1000 + i))
                .unwrap();
        }
        let left = || {
            let mut v: Vec<_> = std::fs::read_dir(&dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            v.sort();
            v
        };
        evict(&dir, 4, 1000);
        assert_eq!(left(), ["1.json", "2.json", "3.json", "4.json"]);
        evict(&dir, 4, 25);
        assert_eq!(left(), ["3.json", "4.json"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
