//! Tryb ćwiczeń: grający utwór rozłożony na wokal, perkusję, bas i resztę, każde z własną głośnością.
use super::job::{self, Worker, RAW};
use super::net::{Net, PARTS};
use super::{cache, emit, failed_event, leave_gpu, on_gpu, runtime, MAX_SECS, TOO_LONG};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;

/// Tyle ostatnio ćwiczonych utworów zostaje na dysku, po ok. 30 MB.
const KEPT: usize = 5;
const REST: &str = "rest.mp3";

// numer włączenia i identyfikator ćwiczonego utworu, pusty przy wyłączonym trybie
static WANT: Mutex<(u64, String)> = Mutex::new((0, String::new()));
// dwa zadania naraz pisałyby do tych samych plików
static JOB: Mutex<()> = Mutex::new(());

fn want() -> MutexGuard<'static, (u64, String)> {
    WANT.lock().unwrap_or_else(|p| p.into_inner())
}

fn dir(id: &str) -> Option<PathBuf> {
    Some(cache()?.join("parts").join(id))
}

fn part(dir: &Path, net: &Net) -> PathBuf {
    dir.join(format!("{}.mp3", net.id))
}

/// Reszta i trzy ścieżki w kolejności `PARTS`; plik reszty dostaje nazwę ostatni, więc jego brak to praca w toku.
fn files(id: &str) -> Option<(PathBuf, Vec<PathBuf>)> {
    let d = dir(id)?;
    let rest = Some(d.join(REST)).filter(|p| p.is_file())?;
    Some((rest, PARTS.iter().map(|n| part(&d, n)).collect()))
}

/// Dla silnika: co grać zamiast tego utworu.
pub(super) fn open(id: &str) -> Option<(PathBuf, Vec<PathBuf>)> {
    if want().1 != id {
        return None;
    }
    let got = files(id)?;
    let now = |f: std::fs::File| f.set_modified(SystemTime::now());
    let _ = std::fs::File::options()
        .append(true)
        .open(&got.0)
        .and_then(now);
    Some(got)
}

/// Ile bajtów trzeba jeszcze pobrać; None, gdy tego utworu albo na tym systemie nie da się podzielić.
pub fn to_download(id: &str) -> Option<u64> {
    let rest = PARTS[1..].iter().filter(|n| !runtime::model_ready(n));
    let rest: u64 = rest.map(|n| n.size).sum();
    (runtime::SUPPORTED && crate::downloads::valid_id(id))
        .then(|| rest + runtime::to_download(&PARTS[0]))
}

/// Pusty identyfikator wyłącza tryb. Zwraca true, gdy wystarczy otworzyć utwór od nowa.
pub fn set(id: &str) -> bool {
    let id = if crate::downloads::valid_id(id) {
        id
    } else {
        ""
    };
    let turn = {
        let mut w = want();
        *w = (w.0 + 1, id.to_string());
        w.0
    };
    if id.is_empty() || files(id).is_some() {
        return true;
    }
    let id = id.to_string();
    let work = move || {
        let _one = JOB.lock().unwrap_or_else(|p| p.into_inner());
        let stop = || want().0 != turn;
        match make(&id, &stop) {
            Ok(()) if !stop() => emit(json!({ "kind": "parts-ready", "id": id })),
            Err(e) if !stop() => {
                crate::diag::warn(format!("[Zenith] practice mode {id}: {e}"));
                want().1.clear();
                let mut v = failed_event(&id, &e);
                v["kind"] = "parts-failed".into();
                emit(v);
            }
            _ => {}
        }
    };
    let made = std::thread::Builder::new()
        .name("practice".into())
        .spawn(work);
    if let Err(e) = made {
        crate::diag::error(format!("[Zenith] no practice thread: {e}"));
    }
    false
}

fn make(id: &str, stop: &dyn Fn() -> bool) -> Result<(), String> {
    if !runtime::runtime_ready() || PARTS.iter().any(|n| !runtime::model_ready(n)) {
        let all: Vec<&Net> = PARTS.iter().collect();
        crate::rt::block_on(super::install(&all, "parts-install"))?;
    }
    if stop() {
        return Err("cancelled".into());
    }
    let url = crate::rt::block_on(crate::stream::get_stream_url(id.to_string(), None))?
        .ok_or("no stream")?;
    let secs = crate::stream_proxy::current_upstream(id)
        .and_then(|u| crate::downloads::duration_from_url(&u.url));
    if secs.is_some_and(|d| d > f64::from(MAX_SECS)) {
        return Err(TOO_LONG.into());
    }
    let d = dir(id).ok_or("no cache dir")?;
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let raw = |i: usize| d.join(format!("{i}.{RAW}"));
    let r = job::decode_to(&url, &raw(0), MAX_SECS, stop).and_then(|()| {
        for (i, net) in PARTS.iter().enumerate() {
            let last = i + 1 == PARTS.len();
            let rest = if last {
                d.join("rest.part")
            } else {
                raw(i + 1)
            };
            let to = [raw(i).as_path(), &rest, &part(&d, net)].map(Path::to_path_buf);
            let done = |v: f32| {
                let v = (i as f32 + v) / PARTS.len() as f32;
                emit(json!({ "kind": "parts-progress", "id": id, "value": v }));
            };
            cut(net, &to, &done, stop)?;
            let _ = std::fs::remove_file(raw(i));
        }
        std::fs::rename(d.join("rest.part"), d.join(REST)).map_err(|e| e.to_string())
    });
    if r.is_err() {
        let _ = std::fs::remove_dir_all(&d);
    }
    r.map(|()| tidy(d.parent()))
}

/// Jedna sieć; gdy karta zawiedzie, ten sam krok idzie jeszcze raz na procesorze.
fn cut(
    net: &'static Net,
    to: &[PathBuf; 3],
    done: &dyn Fn(f32),
    stop: &dyn Fn() -> bool,
) -> Result<(), String> {
    let once = |gpu: bool| {
        let mut w = Worker::start(net, gpu, stop)?;
        w.run(&[&to[0], &to[1], &to[2]], done, stop)
    };
    let gpu = on_gpu();
    match once(gpu) {
        Err(e) if gpu && e != "cancelled" && !e.starts_with("runtime") => {
            leave_gpu(&e);
            once(false)
        }
        r => r,
    }
}

fn tidy(all: Option<&Path>) {
    let dirs = all
        .and_then(|d| std::fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .flatten();
    // bez pliku reszty katalog jest niedokończony, więc idzie pierwszy
    let age = |p: &Path| p.join(REST).metadata().and_then(|m| m.modified()).ok();
    let mut dirs: Vec<_> = dirs.map(|e| (age(&e.path()), e.path())).collect();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.0));
    for (_, p) in dirs.iter().skip(KEPT) {
        let _ = std::fs::remove_dir_all(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_newest_songs_stay() {
        let all = std::env::temp_dir().join(format!("zenith-parts-{}", std::process::id()));
        for i in 0..KEPT + 2 {
            let d = all.join(i.to_string());
            std::fs::create_dir_all(&d).unwrap();
            // „0” nie ma pliku reszty, czyli praca została przerwana
            if i > 0 {
                let f = std::fs::File::create(d.join(REST)).unwrap();
                let at = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000 + i as u64);
                f.set_modified(at).unwrap();
            }
        }
        tidy(Some(&all));
        let mut left: Vec<_> = std::fs::read_dir(&all)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["2", "3", "4", "5", "6"]);
        std::fs::remove_dir_all(&all).unwrap();
    }
}
