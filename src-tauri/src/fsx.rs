use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

static SEQ: AtomicU64 = AtomicU64::new(0);
static SWEPT: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

/// Pliki tymczasowe z innego procesu zostały po zabiciu aplikacji w trakcie zapisu; aplikacja działa w jednej kopii.
fn sweep_orphans(dir: &Path) {
    let mut g = SWEPT.lock().unwrap_or_else(|e| e.into_inner());
    if !g.get_or_insert_with(HashSet::new).insert(dir.to_path_buf()) {
        return;
    }
    drop(g);
    let me = std::process::id();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name();
        if orphan_pid(&name.to_string_lossy()).is_some_and(|pid| pid != me) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn orphan_pid(name: &str) -> Option<u32> {
    let (pid, seq) = name
        .strip_suffix(".tmp")?
        .rsplit_once('.')?
        .1
        .split_once('-')?;
    seq.parse::<u64>().ok()?;
    pid.parse().ok()
}

/// Zapis przez plik tymczasowy i rename: przerwany zapis zostawia poprzednią wersję zamiast uciętego pliku.
pub fn write_atomic(path: &Path, data: impl AsRef<[u8]>) -> std::io::Result<()> {
    write_with(path, |f| f.write_all(data.as_ref()))
}

/// SHA-256 pliku czytanego po 64 KB, bez wczytywania go w całości.
pub fn sha256(path: &Path) -> std::io::Result<[u8; 32]> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match f.read(&mut buf)? {
            0 => return Ok(h.finalize().into()),
            n => h.update(&buf[..n]),
        }
    }
}

/// `write_atomic` dla treści pisanej po kawałku.
pub fn write_with(
    path: &Path,
    fill: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    // bez tworzenia folderu: zapis do usuniętej wtyczki ma się nie udać, a nie odtworzyć jej katalog
    if let Some(dir) = path.parent() {
        sweep_orphans(dir);
    }
    // własna nazwa na każdy zapis: dwa równoległe zapisy do wspólnego .tmp mieszały treść
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(
        ".{}-{}.tmp",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let tmp = path.with_file_name(name);
    let res = std::fs::File::create(&tmp)
        .and_then(|mut f| {
            fill(&mut f)?;
            f.sync_all()
        })
        .and_then(|()| std::fs::rename(&tmp, path));
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_writes_leave_one_whole_file_and_no_temp_files() {
        let dir = std::env::temp_dir().join(format!("zenith-fsx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("state.json");
        std::fs::create_dir_all(&dir).unwrap();
        // po zabitym procesie: cudzy plik tymczasowy znika, obcy plik o podobnej nazwie zostaje
        std::fs::write(dir.join("state.json.4000000001-7.tmp"), "x").unwrap();
        std::fs::write(dir.join("notes.tmp"), "x").unwrap();
        write_atomic(&path, "old").unwrap();
        assert!(!dir.join("state.json.4000000001-7.tmp").exists());
        std::fs::remove_file(dir.join("notes.tmp")).unwrap();
        let bodies: Vec<String> = (0..8).map(|i| i.to_string().repeat(50_000)).collect();
        std::thread::scope(|s| {
            for b in &bodies {
                let path = &path;
                // na Windows równoległy rename bywa odrzucany; ważne, że treść nigdy się nie miesza
                s.spawn(move || {
                    let _ = write_atomic(path, b);
                });
            }
        });
        let got = std::fs::read_to_string(&path).unwrap();
        assert!(got == "old" || bodies.contains(&got));
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
        assert_eq!(left.len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
