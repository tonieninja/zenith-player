// Pobieranie na życzenie i kopie pobranych.
use crate::toast::{self, Tone};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::future::Future;
use zenith_player_lib::{self as zp, prefs};

const GB: u64 = 1024 * 1024 * 1024;
const LIMITS_GB: [u64; 7] = [0, 1, 2, 5, 10, 20, 50];
// tyle niepowodzeń z rzędu to brak sieci albo blokada YouTube, a nie kilka niedostępnych utworów
pub const GIVE_UP: u32 = 5;

/// Trwające „Pobierz całość”: jedno na całą aplikację, kolejne listy się do niego dopisują.
struct Bulk {
    lists: Vec<String>,
    done: usize,
    total: usize,
}

thread_local! {
    static BULK: RefCell<Option<Bulk>> = const { RefCell::new(None) };
    static WAITING: RefCell<VecDeque<Value>> = const { RefCell::new(VecDeque::new()) };
    // download-progress: id i ułamek każdego trwającego pobierania, ostatnio zgłoszone na końcu
    static BUSY: RefCell<Vec<(String, f64)>> = const { RefCell::new(Vec::new()) };
    static COPYING: RefCell<String> = const { RefCell::new(String::new()) };
    // dwa zapisy tego samego utworu naraz dostałyby tę samą nazwę pliku .part
    static EXPORTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub const FORMATS: [&str; 4] = ["original", "mp3", "flac", "wav"];

/// Zapisany format kopii, domyślnie MP3.
pub fn format() -> String {
    prefs::value("zenith_export_format").filter(|f| FORMATS.contains(&f.as_str())).unwrap_or_else(|| "mp3".into())
}

/// FLAC i WAV z Opusa albo AAC nie odzyskają tego, co YouTube już wyciął, więc mają dopisek.
pub fn format_label(f: &str) -> String {
    match f {
        "original" => tr("dlFormatOriginal"),
        "mp3" => "MP3 320 kb/s".into(),
        _ => tr("dlFormatConverted").replace("{fmt}", &f.to_uppercase()),
    }
}

/// dlBusy dla ostatnio zgłoszonego pobierania; pusty, gdy nic się nie pobiera.
pub fn status() -> String {
    BUSY.with(|b| {
        b.borrow()
            .last()
            .map(|(_, f)| tr("dlBusy").replace("{pct}", &format!("{}%", (f * 100.0).round())))
            .unwrap_or_default()
    })
}

/// Zdarzenie silnika download-progress; koniec pobierania odświeża listę Pobranych.
pub fn on_progress(p: &Value) {
    let id = s(p, "id");
    let finished = p["finished"] == true;
    BUSY.with(|b| {
        let mut b = b.borrow_mut();
        b.retain(|x| x.0 != id);
        if !finished {
            let total = p["total"].as_f64().unwrap_or(0.0);
            b.push((id, if total > 0.0 { p["done"].as_f64().unwrap_or(0.0) / total } else { 0.0 }));
        }
    });
    crate::library::dl_status(&status(), &COPYING.with(|c| c.borrow().clone()), finished);
}

fn copying(text: String) {
    COPYING.with(|c| *c.borrow_mut() = text.clone());
    crate::library::dl_status(&status(), &text, false);
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

/// Brak wpisu to wartość domyślna, inaczej „1” znaczy włączone.
fn flag(key: &str, fallback: bool) -> bool {
    prefs::value(key).map_or(fallback, |v| v == "1")
}

fn failed(e: &str) {
    toast::push(&tr("dlFailed").replace("{err}", &toast::error_text(e)), Tone::Error);
}

/// Pobrany ręcznie zostaje, dopóki użytkownik sam go nie usunie.
fn keep(ids: &[String]) {
    crate::autodl::change(|m| m.retain(|id, _| !ids.contains(id)));
}

/// Zapis z tagami i tekstem, gdy ustawienia o to proszą, w granicy limitu miejsca.
pub fn request(t: &Value) -> Option<impl Future<Output = Result<zp::DownloadMeta, String>> + Send + 'static> {
    let id = s(t, "id");
    let cover = [s(t, "coverLarge"), s(t, "cover")].into_iter().find(|c| !c.is_empty());
    // utwór z własnego serwera ma okładkę tylko pod swoim id
    let cover = cover.unwrap_or_else(|| match zp::media_server::is_server_id(&id) {
        true => crate::covers::url(t, crate::covers::Size::Big),
        false => String::new(),
    });
    let meta = json!({
        "id": id,
        "title": s(t, "title"),
        "artist": s(t, "artist").split(" • ").next().unwrap_or(""),
        "album": s(t, "album"),
        "cover": cover,
        "duration": t["durationSec"].as_f64().unwrap_or(0.0),
        "size": 0,
        "savedAt": 0,
    });
    let tags = flag("zenith_download_tags", false);
    // tekst siedzi w tagach, więc bez nich go nie ma
    let lyrics = (tags && flag("zenith_download_lyrics", true)).then(|| {
        json!({
            "lang": zp::innertube::native_lang(),
            "prefs": prefs::value("zenith_lyrics_sources").and_then(|v| serde_json::from_str::<Value>(&v).ok()),
            "smart": crate::settings::plugin_on("smart-lyrics"),
        })
    });
    let gb = prefs::value("zenith_download_limit_gb")
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|g| LIMITS_GB.contains(g))
        .unwrap_or(0);
    let meta = serde_json::from_value::<zp::DownloadMeta>(meta).ok()?;
    Some(zp::downloads_add(meta, Some(tags), lyrics, (gb > 0).then_some(gb * GB)))
}

/// Jeden utwór z menu utworu albo „Pobierz bieżący”.
pub fn add(t: &Value) {
    toast::push(&tr("dlStarted").replace("{title}", &s(t, "title")), Tone::Info);
    keep(&[s(t, "id")]);
    let title = s(t, "title");
    let Some(job) = request(t) else { return };
    let task = zp::rt::spawn(job);
    let _ = slint::spawn_local(async move {
        match task.await.map_err(|e| e.to_string()).and_then(|r| r) {
            Ok(_) => {
                crate::bell::note(crate::bell::Kind::Download, &title, &tr("dlSaved"));
                toast::push(&tr("dlSaved"), Tone::Success)
            }
            Err(e) => failed(&e),
        }
    });
}

/// Kopie w folderze, o który pyta system, po kolei, bo kodowanie MP3 i FLAC zajmuje rdzeń.
pub fn export(ids: Vec<String>) {
    let fmt = serde_json::from_value::<zp::ExportFormat>(json!(format())).unwrap_or(zp::ExportFormat::Mp3);
    if EXPORTING.replace(true) {
        return toast::push(&tr("working"), Tone::Info);
    }
    let _ = slint::spawn_local(async move {
        let Ok(Some(dir)) = zp::rt::spawn_blocking(zp::pick_folder_blocking).await else {
            EXPORTING.set(false);
            return;
        };
        let total = ids.len();
        let (mut ok, mut error) = (0, None);
        for (i, id) in ids.into_iter().enumerate() {
            let step = tr("dlExporting").replace("{n}", &(i + 1).to_string()).replace("{total}", &total.to_string());
            // pojedyncza kopia z menu utworu nie rusza licznika trwającej paczki
            if total == 1 {
                toast::push(&step, Tone::Info);
            } else {
                copying(step);
            }
            match zp::rt::spawn(zp::downloads_export(id, fmt, dir.clone())).await {
                Ok(Ok(_)) => ok += 1,
                Ok(Err(e)) => error = Some(e),
                Err(e) => error = Some(e.to_string()),
            }
        }
        EXPORTING.set(false);
        if total > 1 {
            copying(String::new());
        }
        if ok > 0 {
            let done = tr("dlExported").replace("{n}", &ok.to_string()).replace("{dir}", &dir);
            toast::push_for(&done, Tone::Success, 6000);
        }
        if let Some(e) = error {
            failed(&e);
        }
    });
}

/// Postęp „Pobierz całość” listy `list` jako „n/razem”; pusty, gdy ta lista się nie pobiera.
pub fn progress(list: &str) -> String {
    BULK.with(|b| {
        b.borrow()
            .as_ref()
            .filter(|b| b.lists.iter().any(|l| l == list))
            .map(|b| format!("{}/{}", (b.done + 1).min(b.total), b.total))
            .unwrap_or_default()
    })
}

fn changed() {
    crate::collection::bulk_changed();
    crate::library::bulk_changed();
}

/// Trwa „Pobierz całość”.
pub fn running() -> bool {
    BULK.with(|b| b.borrow().is_some())
}

/// Bieżący utwór pobiera się do końca, reszta odpada.
pub fn stop() {
    WAITING.with(|w| w.borrow_mut().clear());
    BULK.with(|b| {
        if let Some(b) = b.borrow_mut().as_mut() {
            b.total = b.done + 1;
        }
    });
    changed();
}

/// Przycisk „Pobierz całość” listy: drugi klik w trakcie zatrzymuje pobieranie.
pub fn toggle(list: String, tracks: Vec<Value>) {
    if progress(&list).is_empty() {
        all(list, tracks);
    } else {
        stop();
    }
}

/// Pobranie to wybór użytkownika, więc wtyczka pobranych włącza się sama.
pub fn all(list: String, tracks: Vec<Value>) {
    crate::settings::set_plugin_on("offline-downloads", true);
    let ids: Vec<String> = tracks.iter().map(|t| s(t, "id")).collect();
    // spis pobranych czeka na skan folderu przy starcie, a znaczniki to zapis na dysk, więc poza wątkiem okna
    let task = zp::rt::spawn_blocking(move || {
        keep(&ids);
        zp::downloads_list().into_iter().map(|d| d.id).collect::<HashSet<String>>()
    });
    let _ = slint::spawn_local(async move {
        let Ok(have) = task.await else { return };
        queue(list, tracks, have);
    });
}

fn queue(list: String, tracks: Vec<Value>, mut have: HashSet<String>) {
    WAITING.with(|w| have.extend(w.borrow().iter().map(|t| s(t, "id"))));
    let add: Vec<Value> = tracks
        .into_iter()
        .filter(|t| crate::playerview::can_download(&s(t, "id")) && have.insert(s(t, "id")))
        .collect();
    let running = BULK.with(|b| {
        let mut b = b.borrow_mut();
        let Some(b) = b.as_mut() else { return false };
        b.lists.push(list.clone());
        b.total += add.len();
        true
    });
    WAITING.with(|w| w.borrow_mut().extend(add.iter().cloned()));
    if running {
        return changed();
    }
    if add.is_empty() {
        return toast::push(&tr("dlAllNothing"), Tone::Info);
    }
    BULK.with(|b| *b.borrow_mut() = Some(Bulk { lists: vec![list], done: 0, total: add.len() }));
    changed();
    let _ = slint::spawn_local(async {
        let mut lost: Vec<Value> = Vec::new();
        let (mut saved, mut failed, mut in_row, mut error) = (0, 0, 0, String::new());
        while let Some(t) = WAITING.with(|w| w.borrow_mut().pop_front()) {
            let got = match request(&t) {
                Some(job) => zp::rt::spawn(job).await.map_err(|e| e.to_string()).and_then(|r| r),
                None => Err("bad id".into()),
            };
            match got {
                Ok(_) => {
                    saved += 1;
                    in_row = 0;
                }
                // utwór pobierany osobno z menu to nie błąd listy
                Err(e) if e.contains("cancelled") || e.contains("already downloading") => {}
                Err(e) => {
                    failed += 1;
                    in_row += 1;
                    lost.push(t);
                    if in_row >= GIVE_UP || e.contains("downloads limit") {
                        WAITING.with(|w| lost.extend(w.borrow_mut().drain(..)));
                    }
                    error = e;
                }
            }
            BULK.with(|b| {
                if let Some(b) = b.borrow_mut().as_mut() {
                    b.done += 1;
                }
            });
            changed();
        }
        let list = BULK.with(|b| b.borrow_mut().take()).and_then(|b| b.lists.into_iter().next());
        changed();
        if saved == 0 && failed == 0 {
            return toast::push(&tr("dlAllNothing"), Tone::Info);
        }
        let done = tr("dlAllSaved").replace("{n}", &saved.to_string());
        if failed == 0 {
            crate::bell::note(crate::bell::Kind::Download, &done, "");
            return toast::push(&done, Tone::Success);
        }
        let why = tr("dlAllFailed").replace("{n}", &failed.to_string()).replace("{err}", &toast::error_text(&error));
        crate::bell::note(crate::bell::Kind::Download, &done, &why);
        toast::push_action(&format!("{done} {why}"), Tone::Error, 12_000, &tr("retry"), move |_| {
            all(list.clone().unwrap_or_default(), lost.clone());
        });
    });
}
