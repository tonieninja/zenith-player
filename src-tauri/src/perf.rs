//! Znaczniki czasu do pomiarów szybkości: działają tylko z `ZENITH_TRACE=1`, a zbiera je `scripts/qa/speed.spec.ts`.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

static ON: OnceLock<bool> = OnceLock::new();
static MARKS: Mutex<Vec<(String, f64)>> = Mutex::new(Vec::new());
static FIRST_SAMPLE: AtomicU64 = AtomicU64::new(0);
const KEEP: usize = 5000;

fn on() -> bool {
    *ON.get_or_init(|| std::env::var("ZENITH_TRACE").as_deref() == Ok("1"))
}

// zegar ścienny, bo tym samym mierzy okno (performance.timeOrigin) i skrypt, który uruchomił aplikację
fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

pub(crate) fn mark(label: impl Into<String>) {
    if !on() {
        return;
    }
    let (label, ms) = (label.into(), now_ms());
    eprintln!("[trace {ms:.0}] {label}");
    let mut marks = MARKS.lock().unwrap_or_else(|p| p.into_inner());
    if marks.len() < KEEP {
        marks.push((label, ms));
    }
}

/// Wołane z wątku audio przy pierwszej próbce nowego źródła, więc bez blokad i alokacji.
pub(crate) fn first_sample() {
    if ON.get() == Some(&true) {
        FIRST_SAMPLE.store(now_ms().to_bits(), Ordering::Relaxed);
    }
}

#[derive(serde::Serialize)]
pub struct Marks {
    marks: Vec<(String, f64)>,
    first_sample: f64,
}

#[tauri::command]
pub fn perf_marks() -> Marks {
    Marks {
        marks: MARKS.lock().unwrap_or_else(|p| p.into_inner()).clone(),
        first_sample: f64::from_bits(FIRST_SAMPLE.load(Ordering::Relaxed)),
    }
}
