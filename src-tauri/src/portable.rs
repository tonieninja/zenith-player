use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::host::Dirs;
use crate::updater::{kind, Kind};

const FOLDER: &str = "Zenith data";
const AWAY: &str = "other computers";

/// Zenith zapełni to sam jeszcze raz; pobranych utworów bywa za dużo na kopiowanie, więc mają `downloads::link_index`.
const LEFT: [&str; 14] = [
    "audio",
    "bench",
    "covers",
    "downloads",
    "heard",
    "karaoke/parts",
    "localstorage.4x",
    "player-js",
    "update",
    "video",
    "webview-google-login",
    "webview-pot",
    "yt-dlp",
    "zenith.db.4x",
];
/// Jedyna część profilu okna z 4.x, którą czyta `from4`.
const OLD_PAGE: &str = "EBWebView/Default/Local Storage";

/// Folder na dane obok przenośnego exe. None: zostają w profilu Windows, bo to nie portable albo nie da się tu pisać.
pub(crate) fn root(id: &str) -> Option<&'static Path> {
    static ROOT: OnceLock<Option<PathBuf>> = OnceLock::new();
    ROOT.get_or_init(|| {
        if !crate::updater::is_portable() {
            return None;
        }
        let dir = std::env::current_exe().ok()?.with_file_name(FOLDER);
        // inna kopia właśnie pisze do bazy w profilu, więc przeprowadzka czeka na start bez niej
        if !crate::single::running(id) {
            // pusty folder założony ręcznie znaczy „trzymaj tutaj, nawet w OneDrive”
            let asked = std::fs::remove_dir(&dir).is_ok();
            let clouds = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"];
            let clouds = clouds.iter().filter_map(std::env::var_os);
            if !dir.is_dir() && (asked || !synced(&dir, clouds.map(PathBuf::from))) {
                if let Err(e) = settle(&Dirs::profile(id)?, &dir) {
                    crate::diag::warn(format!("[zenith] data stays in the Windows profile: {e}"));
                }
            }
        }
        if !dir.is_dir() || !crate::updater::writable(&dir) {
            return None;
        }
        let env = |k: &str| std::env::var(k).unwrap_or_default();
        hand_over(
            &dir,
            &format!("{} {}", env("COMPUTERNAME"), env("USERNAME")),
        );
        Some(dir)
    })
    .as_deref()
}

/// OneDrive wysyłałby bazę w połowie zapisu i do 1 GB zagranych utworów; często obejmuje też Pulpit.
fn synced(dir: &Path, mut clouds: impl Iterator<Item = PathBuf>) -> bool {
    let low = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    let dir = low(dir);
    clouds.any(|c| !c.as_os_str().is_empty() && dir.starts_with(low(&c)))
}

/// Zalogowania szyfruje konto Windows, więc na innym komputerze czekają w podfolderze, aż dane do niego wrócą.
fn hand_over(dir: &Path, me: &str) {
    let mark = dir.join("computer");
    let me = crate::export_file::safe_name(me);
    let was = std::fs::read_to_string(&mark).unwrap_or_default();
    if was == me {
        return;
    }
    let carry = |from: &Path, to: &Path, all: bool| {
        for e in std::fs::read_dir(from).into_iter().flatten().flatten() {
            if !all && !crate::secret_store::is_sealed(&e.path()) {
                continue;
            }
            let _ = std::fs::create_dir_all(to);
            if let Err(e) = std::fs::rename(e.path(), to.join(e.file_name())) {
                crate::diag::warn(format!("[zenith] sign-in of another computer: {e}"));
            }
        }
    };
    let away = dir.join(AWAY);
    if !was.is_empty() {
        carry(dir, &away.join(crate::export_file::safe_name(&was)), false);
    }
    carry(&away.join(&me), dir, true);
    let _ = std::fs::remove_dir(away.join(&me));
    if let Err(e) = crate::fsx::write_atomic(&mark, me.as_bytes()) {
        crate::diag::warn(format!("[zenith] computer name not saved: {e}"));
    }
}

/// Wylogowanie ma objąć też kopię w starym profilu, chyba że po przeprowadzce używa jej wersja z instalatora.
pub(crate) fn forget_old_sign_in() {
    let id = crate::host::id();
    let moved = root(id).and_then(|dir| std::fs::metadata(dir).ok()?.created().ok());
    if let (Some(moved), Some(old)) = (moved, Dirs::profile(id)) {
        forget_older(&old.data, moved);
    }
}

fn forget_older(old: &Path, moved: std::time::SystemTime) {
    for name in ["ytm_session.json", "ytm_accounts.json"] {
        let file = old.join(name);
        let when = std::fs::metadata(&file).and_then(|m| m.modified());
        if when.is_ok_and(|t| t <= moved) {
            if let Err(e) = std::fs::remove_file(&file) {
                crate::diag::warn(format!("[zenith] old sign-in not removed: {e}"));
            }
        }
    }
}

/// Kopia danych z profilu; folder dostaje właściwą nazwę dopiero cały, żeby przerwana nie uchodziła za gotową.
fn settle(old: &Dirs, dir: &Path) -> io::Result<()> {
    let tmp = with_suffix(dir, &std::process::id().to_string());
    let done = fill(old, &tmp).and_then(|()| {
        let mut tries = 0;
        // antywirus trzyma świeże pliki jeszcze przez chwilę, a wtedy Windows nie zmieni nazwy folderu
        while let Err(e) = std::fs::rename(&tmp, dir) {
            tries += 1;
            if tries == 30 || dir.is_dir() {
                return Err(e);
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        Ok(())
    });
    if done.is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    } else if let Some(near) = dir.parent() {
        // połówki po przeprowadzkach przerwanych zabiciem programu albo wyjęciem dysku
        for e in std::fs::read_dir(near).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let pid = name.strip_prefix(FOLDER).and_then(|n| n.strip_prefix('.'));
            if pid.is_some_and(|p| p.parse::<u32>().is_ok()) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    done
}

fn fill(old: &Dirs, new: &Path) -> io::Result<()> {
    std::fs::create_dir(new)?;
    for from in [&old.data, &old.local_data] {
        if from.is_dir() {
            copy(from, new, Path::new(""))?;
        }
    }
    let songs = [&old.local_data, &old.data].map(|d| d.join("downloads"));
    match songs.iter().find(|d| d.is_dir()) {
        Some(d) => crate::downloads::link_index(d, &new.join("downloads")),
        None => Ok(()),
    }
}

fn copy(from: &Path, to: &Path, inside: &Path) -> io::Result<()> {
    for e in std::fs::read_dir(from.join(inside))? {
        let rel = inside.join(e?.file_name());
        if left(&rel) {
            continue;
        }
        let (src, dst) = (from.join(&rel), to.join(&rel));
        if src.is_dir() {
            std::fs::create_dir_all(&dst)?;
            copy(from, to, &rel)?;
        } else if rel.starts_with("karaoke") {
            // modele mają setki MB: na tym samym dysku wystarczy drugie dowiązanie, na innym pobiorą się same
            let _ = std::fs::hard_link(&src, &dst);
        } else {
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

fn left(rel: &Path) -> bool {
    let rel = rel.to_string_lossy().replace('\\', "/");
    let song = rel.starts_with("karaoke/") && (rel.ends_with(".mp3") || rel.ends_with(".part"));
    let page = rel.starts_with(OLD_PAGE) || OLD_PAGE.starts_with(&rel);
    LEFT.contains(&rel.as_str()) || song || rel.starts_with("EBWebView") && !page
}

/// Goły exe, także ten, którego pilnuje Scoop.
pub fn is_portable() -> bool {
    crate::updater::is_portable() || managed()
}

pub fn cleanup_old_exe() {
    if !is_portable() {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(with_suffix(&exe, "old"));
    }
}

pub(crate) fn managed() -> bool {
    cfg!(windows) && !cfg!(debug_assertions) && kind() == Kind::Managed
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".");
    s.push(suffix);
    PathBuf::from(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_moves_next_to_the_exe_without_caches_and_keeps_its_songs() {
        let home = std::env::temp_dir().join(format!("zenith-portable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let old = Dirs {
            data: home.join("Roaming"),
            local_data: home.join("Local"),
            cache: home.join("Local"),
            config: home.join("Roaming"),
            log: home.join("Local/logs"),
        };
        let put = |file: &str, text: &str| {
            let p = home.join(file);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        let kept = [
            "Roaming/zenith.db",
            "Roaming/plugins/own/main.js",
            "Local/favorites.json",
            "Local/karaoke/1.32/a.dll",
            "Local/EBWebView/Default/Local Storage/leveldb/1.log",
        ];
        let gone = [
            "Local/covers/a.webp",
            "Local/karaoke/dQw4w9WgXcQ.mp3",
            "Local/karaoke/parts/x/rest",
            "Local/EBWebView/Default/Cache/1",
            "Local/yt-dlp/yt-dlp.exe",
        ];
        for f in kept.iter().chain(&gone) {
            put(f, f);
        }
        let song = "Local/downloads/A - B [dQw4w9WgXcQ].webm";
        put(song, "song");
        put(
            "Local/downloads/index.json",
            r#"[{"id":"dQw4w9WgXcQ","title":"B","file":"A - B [dQw4w9WgXcQ].webm"}]"#,
        );

        let dir = home.join("Zenith data");
        settle(&old, &dir).unwrap();
        let there = |f: &str| dir.join(f.split_once('/').unwrap().1).exists();
        assert!(kept.iter().all(|f| there(f) && home.join(f).exists()));
        assert!(!gone.iter().any(|f| there(f)));
        assert!(home.join(song).exists() && !there(song));
        let index = std::fs::read_to_string(dir.join("downloads/index.json")).unwrap();
        let list: serde_json::Value = serde_json::from_str(&index).unwrap();
        let file = Path::new(list[0]["file"].as_str().unwrap());
        assert!(file.is_absolute() && file.is_file());

        // drugi start naraz: gotowy folder zostaje, a po próbie nie ma śladu
        std::fs::write(dir.join("zenith.db"), "newer").unwrap();
        assert!(synced(&dir, [home.clone()].into_iter()));
        assert!(!synced(
            &dir,
            [PathBuf::new(), home.join("Zen")].into_iter()
        ));
        assert!(settle(&old, &dir).is_err());
        assert_eq!(std::fs::read(dir.join("zenith.db")).unwrap(), b"newer");
        assert_eq!(std::fs::read_dir(&home).unwrap().count(), 3);

        // nowy użytkownik nie ma profilu, więc dostaje pusty folder
        let none = home.join("none");
        let empty = Dirs {
            data: none.clone(),
            local_data: none.clone(),
            ..old.clone()
        };
        let fresh = home.join("fresh");
        settle(&empty, &fresh).unwrap();
        assert_eq!(std::fs::read_dir(&fresh).unwrap().count(), 0);

        // przy udanej przeprowadzce znikają połówki po przerwanych, a folder użytkownika zostaje
        std::fs::remove_dir_all(&dir).unwrap();
        put("Zenith data.123/zenith.db", "half");
        put("Zenith data.old/zenith.db", "mine");
        settle(&old, &dir).unwrap();
        assert!(!home.join("Zenith data.123").exists() && home.join("Zenith data.old").exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn sign_ins_wait_for_their_own_computer() {
        let dir = std::env::temp_dir().join(format!("zenith-computers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let session = dir.join("ytm_session.json");
        let now = || std::fs::read_to_string(&session).unwrap_or_default();
        std::fs::write(dir.join("prefs.json"), "{}").unwrap();
        std::fs::write(&session, "ZDP1 home").unwrap();
        hand_over(&dir, "HOME ala");
        assert_eq!(now(), "ZDP1 home");
        hand_over(&dir, "WORK ala");
        assert_eq!(now(), "");
        assert!(dir.join("prefs.json").exists());
        std::fs::write(&session, "ZDP1 work").unwrap();
        hand_over(&dir, "HOME ala");
        assert_eq!(now(), "ZDP1 home");
        hand_over(&dir, "WORK ala");
        assert_eq!(now(), "ZDP1 work");

        forget_older(&dir, std::time::UNIX_EPOCH);
        assert_eq!(now(), "ZDP1 work");
        forget_older(&dir, std::time::SystemTime::now());
        assert_eq!(now(), "");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
