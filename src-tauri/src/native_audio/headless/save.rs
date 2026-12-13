use super::*;

// zapis stanu przychodzi z kilku wątków, a take_restore przepisuje plik; jedna blokada na oba
pub(super) static STATE_SAVE: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(super) fn state_path() -> Option<std::path::PathBuf> {
    let e = engine()?;
    let dir = e.app.as_ref()?.path().app_data_dir().ok()?;
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join("headless_state.json"))
}

pub fn save_state() {
    let Some(p) = state_path() else { return };
    // blokada już przed migawką, bo take_restore wpadał między nią a zapis i wracało stare „ext”
    let _g = STATE_SAVE.lock().unwrap_or_else(|e| e.into_inner());
    let s = snapshot();
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Saved<'a> {
        plan: &'a Value,
        progress: f64,
        was_playing: bool,
        moved: bool,
        ext: Value,
        saved_at: u64,
    }
    let ext = plugins::persist();
    let saved_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    // z pożyczonego planu, bo json! kopiował całą kolejkę (kilka MB) przy każdym seeku i utworze w zasobniku
    let bytes = h(|h| {
        serde_json::to_vec(&Saved {
            plan: &h.plan,
            progress: s.t,
            was_playing: !s.paused,
            moved: h.moved,
            ext,
            saved_at,
        })
    });
    let Ok(bytes) = bytes else { return };
    if let Err(e) = crate::fsx::write_atomic(&p, bytes) {
        crate::diag::warn(format!("[zenith] engine state not saved: {e}"));
    }
}

/// Pozycja przed historią: zapis odtworzenia zeruje licznik bieżącego utworu.
pub fn save_on_quit() {
    save_state();
    log_current(h(|h| h.heard));
}

/// Zapisany stan i liczniki; te od razu wypadają z pliku, żeby nie liczyć ich drugi raz.
pub(in super::super) fn read_saved(p: &std::path::Path) -> (Value, Option<Value>) {
    let mut disk = std::fs::read_to_string(p)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    let ext = disk.as_object_mut().and_then(|o| o.remove("ext"));
    if ext.is_some() {
        let _ = crate::fsx::write_atomic(p, disk.to_string());
    }
    (disk, ext)
}

pub fn take_restore(s: Snapshot) -> Value {
    let (disk, ext) = {
        // wszystko pod blokadą zapisu, inaczej liczniki oddane oknu wracały jeszcze raz do pliku
        let _g = STATE_SAVE.lock().unwrap_or_else(|e| e.into_inner());
        let (disk, saved) = state_path().map(|p| read_saved(&p)).unwrap_or_default();
        // te z pliku liczą się tylko po starcie aplikacji
        (disk, plugins::take().or(saved))
    };
    h(|h| {
        serde_json::json!({
            "plan": h.plan,
            "moved": std::mem::replace(&mut h.moved, false),
            "pending": h.busy,
            "volume": with(|st| st.master),
            "snap": s,
            "disk": disk,
            "ext": ext,
        })
    })
}
