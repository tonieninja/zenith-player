use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

static ON: OnceLock<bool> = OnceLock::new();
static FIRST_SAMPLE: AtomicU64 = AtomicU64::new(0);

fn on() -> bool {
    *ON.get_or_init(|| {
        let on = std::env::var("ZENITH_TRACE").as_deref() == Ok("1");
        if on {
            std::thread::spawn(|| loop {
                match FIRST_SAMPLE.swap(0, Ordering::Relaxed) {
                    0 => std::thread::sleep(Duration::from_millis(5)),
                    at => eprintln!("[trace {:.0}] first sample", f64::from_bits(at)),
                }
            });
        }
        on
    })
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

pub(crate) fn mark(label: impl Into<String>) {
    if on() {
        eprintln!("[trace {:.0}] {}", now_ms(), label.into());
    }
}

pub(crate) fn first_sample() {
    if ON.get() == Some(&true) {
        FIRST_SAMPLE.store(now_ms().to_bits(), Ordering::Relaxed);
    }
}
