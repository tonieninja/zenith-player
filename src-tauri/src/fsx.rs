use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(0);

/// Zapis przez plik tymczasowy i rename: przerwany zapis zostawia poprzednią wersję zamiast uciętego pliku.
pub fn write_atomic(path: &Path, data: impl AsRef<[u8]>) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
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
            f.write_all(data.as_ref())?;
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
        write_atomic(&path, "old").unwrap();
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
