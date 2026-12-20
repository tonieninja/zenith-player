use super::*;

pub(super) static STATE_SAVE: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(super) fn state_path() -> Option<std::path::PathBuf> {
    let _e = engine()?;
    let dir = crate::host::data_dir().ok()?;
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join("headless_state.json"))
}

pub fn save_state() {
    static WAITING: AtomicBool = AtomicBool::new(false);
    if !WAITING.swap(true, Ordering::SeqCst) {
        crate::rt::spawn_blocking(|| {
            WAITING.store(false, Ordering::SeqCst);
            save_now();
        });
    }
}

fn save_now() {
    let Some(p) = state_path() else { return };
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
    let bytes = h(|h| {
        serde_json::to_vec(&Saved {
            plan: &h.plan,
            progress: h.resume.filter(|_| !s.has_source).unwrap_or(s.t),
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

pub fn save_on_quit() {
    save_now();
    if let Some(play) = take_play(h(|h| h.heard)) {
        let _ = crate::db::log_play(&play);
    }
}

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

pub fn shown_position(s: &crate::native_audio::Snapshot) -> f64 {
    h(|h| h.resume).filter(|_| !s.has_source).unwrap_or(s.t)
}

pub fn resume_saved() -> Option<bool> {
    let p = state_path()?;
    let (disk, ext) = {
        let _g = STATE_SAVE.lock().unwrap_or_else(|e| e.into_inner());
        read_saved(&p)
    };
    let mut plan = disk["plan"].clone();
    if !plan.is_object() {
        return None;
    }
    plan["playing"] = Value::Bool(false);
    set_plan(plan);
    if let Some(ext) = ext {
        plugins::restore(&ext);
    }
    let t = disk["progress"]
        .as_f64()
        .filter(|t| t.is_finite() && *t > 0.0);
    h(|h| h.resume = t);
    warm_saved();
    Some(disk["wasPlaying"].as_bool().unwrap_or(false))
}

pub fn take_restore(s: Snapshot) -> Value {
    let (disk, ext) = {
        let _g = STATE_SAVE.lock().unwrap_or_else(|e| e.into_inner());
        let (disk, saved) = state_path().map(|p| read_saved(&p)).unwrap_or_default();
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
