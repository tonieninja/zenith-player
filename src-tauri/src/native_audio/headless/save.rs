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
            crate::remote::publish_changed();
            save_now();
        });
    }
}

static YIELDED: AtomicBool = AtomicBool::new(false);

pub fn yield_queue() {
    let Some(p) = state_path() else { return };
    let _g = STATE_SAVE.lock().unwrap_or_else(|e| e.into_inner());
    YIELDED.store(true, Ordering::SeqCst);
    let kept = serde_json::json!({ "ext": plugins::persist() });
    if let Err(e) = crate::fsx::write_atomic(&p, kept.to_string()) {
        crate::diag::warn(format!(
            "[zenith] queue from the backup may not return: {e}"
        ));
    }
}

fn save_now() -> bool {
    let Some(p) = state_path() else { return false };
    let _g = STATE_SAVE.lock().unwrap_or_else(|e| e.into_inner());
    if YIELDED.load(Ordering::SeqCst) {
        return false;
    }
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
    static LAST: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let mut bytes = Vec::with_capacity(LAST.load(Ordering::Relaxed) + 4096);
    let written = h(|h| {
        let i = index(&h.plan);
        if let Some((t, d)) = h.plan["queue"].get_mut(i).zip(s.d.filter(|_| s.has_source)) {
            if t["durationSec"].as_f64().unwrap_or(0.0) <= 0.0 {
                t["durationSec"] = d.into();
            }
        }
        let saved = Saved {
            plan: &h.plan,
            progress: h.resume.filter(|_| !s.has_source).unwrap_or(s.t),
            was_playing: !s.paused,
            moved: h.moved,
            ext,
            saved_at,
        };
        serde_json::to_writer(&mut bytes, &saved)
    });
    if written.is_err() {
        return false;
    }
    LAST.store(bytes.len(), Ordering::Relaxed);
    crate::fsx::write_atomic(&p, bytes)
        .inspect_err(|e| crate::diag::warn(format!("[zenith] engine state not saved: {e}")))
        .is_ok()
}

const PLACE_EVERY: Duration = Duration::from_secs(12);

pub(super) fn save_place(t: f64) {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    {
        let mut last = LAST.lock().unwrap_or_else(|p| p.into_inner());
        if last.is_some_and(|l| l.elapsed() < PLACE_EVERY) {
            return;
        }
        *last = Some(std::time::Instant::now());
    }
    let id = h(|h| track_id(&h.plan, index(&h.plan)));
    crate::rt::spawn_blocking(move || {
        let Some(p) = place_path() else { return };
        let place = serde_json::json!({ "id": id, "t": t, "at": crate::db::now_ms() });
        let _ = crate::fsx::write_atomic(&p, place.to_string());
    });
}

fn place_path() -> Option<std::path::PathBuf> {
    Some(state_path()?.with_file_name("headless_place.json"))
}

fn later_place(disk: &Value, place: &Value) -> Option<f64> {
    let i = index(&disk["plan"]);
    let same = place["id"].is_string() && disk["plan"]["queue"][i]["id"] == place["id"];
    let newer = place["at"].as_u64()? > disk["savedAt"].as_u64().unwrap_or(0);
    place["t"].as_f64().filter(|_| same && newer)
}

pub fn save_on_quit() {
    save_now();
    if let Some(play) = take_play(h(|h| h.heard)) {
        let _ = crate::db::log_play(&play);
    }
}

pub(in super::super) fn read_saved(p: &std::path::Path) -> (Value, Option<Value>) {
    let mut disk = match std::fs::read(p) {
        Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|e| {
            crate::diag::warn(format!("[zenith] saved queue set aside: {e}"));
            let _ = std::fs::rename(p, p.with_extension("json.broken"));
            Value::Null
        }),
        Err(_) => Value::Null,
    };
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
    let (mut disk, ext) = {
        let _g = STATE_SAVE.lock().unwrap_or_else(|e| e.into_inner());
        read_saved(&p)
    };
    let place = place_path().and_then(|p| std::fs::read_to_string(p).ok());
    let place = place
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    let old = crate::from4::queue(disk["savedAt"].as_u64().unwrap_or(0));
    let moved = old.is_some();
    if let Some(old) = old {
        disk = old;
    }
    let later = later_place(&disk, &place);
    let mut plan = disk["plan"].take();
    if !plan.is_object() {
        return None;
    }
    plan["playing"] = Value::Bool(false);
    if let Some(q) = plan.get_mut("queue").and_then(Value::as_array_mut) {
        *q = slim_all(std::mem::take(q));
    }
    set_plan(plan);
    if let Some(ext) = ext {
        plugins::restore(&ext);
    }
    let t = later
        .or(disk["progress"].as_f64())
        .filter(|t| t.is_finite() && *t > 0.0);
    h(|h| h.resume = t);
    if !moved || save_now() {
        crate::from4::forget_queue();
    }
    warm_saved();
    Some(disk["wasPlaying"].as_bool().unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_place_saved_after_the_state_wins() {
        let disk = json!({ "plan": { "queue": [{ "id": "a" }, { "id": "b" }], "index": 1 }, "savedAt": 100 });
        let at = |id: &str, at: u64| later_place(&disk, &json!({ "id": id, "t": 42.0, "at": at }));
        assert_eq!(at("b", 101), Some(42.0));
        assert_eq!(at("b", 99), None);
        assert_eq!(at("a", 101), None);
        assert_eq!(later_place(&disk, &Value::Null), None);
    }
}
