//! Zagrane utwory na dysku: następnym razem ruszają od razu i grają też bez sieci (`zenith_heard_mb`, 0 wyłącza).
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use crate::quality::Tier;

const DEFAULT_MB: u64 = 1024;
// kilkugodzinne nagranie wypchnęłoby wszystko inne
const FILE_MAX: u64 = 48 * 1024 * 1024;
/// 256 kb/s z konta Premium, czyli lepiej niż `Tier::High` bez niego.
const PREMIUM: u8 = 3;

/// Plik `<id>.<jakość>.<głośność w tysięcznych dB albo x>`; głośność zna tylko odpowiedź YouTube z dnia pobrania.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Kept {
    grade: u8,
    db: Option<f64>,
}

fn parse(name: &str) -> Option<(&str, Kept)> {
    let (id, rest) = name.split_at_checked(11)?;
    let (grade, db) = rest.strip_prefix('.')?.split_once('.')?;
    let kept = Kept {
        grade: grade.parse().ok()?,
        db: match db {
            "x" => None,
            n => Some(n.parse::<i32>().ok()? as f64 / 1000.0),
        },
    };
    crate::downloads::valid_id(id).then_some((id, kept))
}

fn name(id: &str, k: Kept) -> String {
    let db = k.db.map_or("x".into(), |d| format!("{:.0}", d * 1000.0));
    format!("{id}.{}.{db}", k.grade)
}

struct Shelf {
    dir: PathBuf,
    files: Mutex<HashMap<String, Kept>>,
}

impl Shelf {
    fn open(dir: PathBuf) -> Option<Self> {
        std::fs::create_dir_all(&dir).ok()?;
        let mut files = HashMap::new();
        for e in std::fs::read_dir(&dir).ok()?.flatten() {
            let n = e.file_name();
            match n.to_str().and_then(parse) {
                Some((id, k)) => {
                    files.insert(id.to_string(), k);
                }
                // zapis przerwany zamknięciem programu
                None => {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        Some(Self {
            dir,
            files: Mutex::new(files),
        })
    }

    fn files(&self) -> std::sync::MutexGuard<'_, HashMap<String, Kept>> {
        self.files.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn get(&self, id: &str, least: u8) -> Option<(PathBuf, Kept)> {
        let k = *self.files().get(id).filter(|k| k.grade >= least)?;
        let p = self.dir.join(name(id, k));
        if p.is_file() {
            return Some((p, k));
        }
        self.files().remove(id);
        None
    }

    fn put(&self, id: &str, k: Kept, mut from: impl Read, max: u64) -> std::io::Result<()> {
        let part = self.dir.join(format!("{id}.part"));
        let done = std::fs::File::create(&part)
            .and_then(|mut f| std::io::copy(&mut from, &mut f).and_then(|_| f.sync_all()))
            .and_then(|_| std::fs::rename(&part, self.dir.join(name(id, k))));
        if done.is_err() {
            let _ = std::fs::remove_file(&part);
            return done;
        }
        if let Some(old) = self.files().insert(id.into(), k).filter(|old| *old != k) {
            let _ = std::fs::remove_file(self.dir.join(name(id, old)));
        }
        crate::cover_cache::trim(&self.dir, max, max - max / 10);
        Ok(())
    }

    fn drop_one(&self, id: &str) {
        if let Some(k) = self.files().remove(id) {
            let _ = std::fs::remove_file(self.dir.join(name(id, k)));
        }
    }
}

fn shelf() -> Option<&'static Shelf> {
    static SHELF: OnceLock<Option<Shelf>> = OnceLock::new();
    SHELF
        .get_or_init(|| Shelf::open(crate::host::cache_dir().ok()?.join("heard")))
        .as_ref()
}

/// Limit w bajtach; 0 to wyłączone.
fn limit() -> u64 {
    let mb = crate::prefs::value("zenith_heard_mb").and_then(|v| v.parse().ok());
    mb.unwrap_or(DEFAULT_MB) * 1024 * 1024
}

fn grade(t: Tier) -> u8 {
    match t {
        Tier::Low => 0,
        Tier::Normal => 1,
        Tier::High => 2,
    }
}

fn wanted() -> u8 {
    match crate::quality::tier() {
        Tier::High if crate::stream::plays_premium() => PREMIUM,
        t => grade(t),
    }
}

/// Plik zagranego utworu; `any` bierze też gorszą jakość niż dziś ustawiona, bo bez sieci lepszej nie będzie.
pub fn file(id: &str, any: bool) -> Option<PathBuf> {
    if limit() == 0 {
        return None;
    }
    let (p, k) = shelf()?.get(id, if any { 0 } else { wanted() })?;
    if let Some(db) = k.db {
        crate::player::remember_loudness(id, db);
    }
    crate::cover_cache::touch(&p);
    Some(p)
}

pub fn forget(id: &str) {
    if let Some(s) = shelf() {
        s.drop_one(id);
    }
}

/// Zmieniony limit działa od razu; 0 czyści wszystko.
pub fn limit_changed() {
    crate::rt::spawn_blocking(|| {
        if let Some(s) = shelf() {
            crate::cover_cache::trim(&s.dir, limit(), limit());
        }
    });
}

/// Odkłada w całości pobrany strumień z adresu proxy; `data` czyta go od początku.
pub fn keep(url: &str, len: u64, data: impl Read) {
    let id = url
        .split_once("/zenith/")
        .and_then(|(_, r)| r.split('/').nth(1));
    let Some(id) = id.filter(|id| crate::downloads::valid_id(id)) else {
        return;
    };
    let max = limit();
    if len == 0
        || len > FILE_MAX.min(max / 4)
        || crate::native_audio::is_private()
        || crate::downloads::has_file(id)
    {
        return;
    }
    // bez wpisu nie wiadomo, w jakiej jakości przyszedł
    let Some((from, tier)) = crate::stream::cached(id) else {
        return;
    };
    let grade = match crate::player::query_param(&from, "itag").as_deref() {
        Some("141" | "774") => PREMIUM,
        // AAC 128 kb/s z HLS nie może na stałe zastąpić lepszego Opusa
        _ if crate::hls::is(&from) => grade(tier).min(1),
        _ => grade(tier),
    };
    let Some(s) = shelf().filter(|s| s.get(id, grade).is_none()) else {
        return;
    };
    let kept = Kept {
        grade,
        db: crate::player::loudness_db(id),
    };
    if let Err(e) = s.put(id, kept, data, max) {
        crate::diag::warn(format!("[Zenith] keeping a played song: {e}"));
    }
}

/// Folder dla rozmiaru zajętego miejsca.
pub fn dir() -> Option<&'static Path> {
    shelf().map(|s| s.dir.as_path())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_played_song_comes_back_in_the_same_or_better_quality() {
        let dir = std::env::temp_dir().join(format!("zenith-heard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Shelf::open(dir.clone()).unwrap();
        let (id, other) = ("dQw4w9WgXcQ", "a-b_c-d_e-f");
        let k = |grade, db| Kept { grade, db };
        s.put(id, k(1, Some(-7.12)), &b"normal"[..], 1000).unwrap();
        assert!(s.get(id, 2).is_none(), "gorsza niż chciana");
        assert_eq!(s.get(id, 0).unwrap().1, k(1, Some(-7.12)));
        s.put(id, k(2, None), &[1u8; 40][..], 1000).unwrap();
        std::fs::write(dir.join("resztka.part"), b"x").unwrap();
        // po restarcie zostaje lepsza kopia, a przerwany zapis znika
        let s = Shelf::open(dir.clone()).unwrap();
        let (p, kept) = s.get(id, 2).unwrap();
        assert_eq!(
            (std::fs::read(&p).unwrap(), kept),
            (vec![1u8; 40], k(2, None))
        );
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        // najdawniej grany wypada, gdy brakuje miejsca
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(&p)
            .unwrap()
            .set_modified(old)
            .unwrap();
        s.put(other, k(0, None), &[7u8; 60][..], 90).unwrap();
        assert!(s.get(id, 0).is_none() && s.get(other, 0).is_some());
        s.drop_one(other);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_our_names_are_read() {
        let kept = parse("dQw4w9WgXcQ.3.-7120").unwrap();
        assert_eq!(
            kept,
            (
                "dQw4w9WgXcQ",
                Kept {
                    grade: 3,
                    db: Some(-7.12)
                }
            )
        );
        assert_eq!(name(kept.0, kept.1), "dQw4w9WgXcQ.3.-7120");
        for bad in [
            "dQw4w9WgXcQ.part",
            "../4w9WgXcQ.1.x",
            "łłłłłłł.1.x",
            "x",
            "dQw4w9WgXcQ.1.1.2",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }
}
