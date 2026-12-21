// Zenith: wątki liczące piksele dużych klatek; między klatkami śpią. Opis w vendor/PATCHES.md.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};

/// Więcej niż cztery już nie skraca klatki, bo zostaje złożenie sceny i kopiowanie do okna.
const MOST: usize = 4;

/// Mniejszy obszar jeden wątek narysuje, zanim pozostałe się obudzą.
pub const WORTH: usize = 100_000;

#[derive(Clone, Copy)]
struct Job {
    run: *const (dyn Fn(usize) + Sync),
    parts: usize,
}

// SAFETY: `run` czeka na wszystkie wątki, więc wskazywane domknięcie żyje, dopóki ktokolwiek go używa
unsafe impl Send for Job {}

#[derive(Default)]
struct Pool {
    job: Mutex<(usize, Option<Job>)>,
    wake: Condvar,
    // numer ostatniego zadania także poza blokadą, żeby wątek mógł na nie chwilę poczekać bez zasypiania
    turn: AtomicUsize,
    left: AtomicUsize,
}

pub fn threads() -> usize {
    static N: OnceLock<usize> = OnceLock::new();
    *N.get_or_init(|| std::thread::available_parallelism().map_or(1, |n| n.get() / 2).clamp(1, MOST))
}

fn pool() -> &'static Pool {
    static POOL: OnceLock<&'static Pool> = OnceLock::new();
    POOL.get_or_init(|| {
        let pool: &'static Pool = Box::leak(Box::default());
        for part in 1..threads() {
            let named = std::thread::Builder::new().name("zenith-paint".into()).stack_size(256 << 10);
            named.spawn(move || work(pool, part)).expect("paint thread");
        }
        pool
    })
}

/// Zenith: klatka ma pierwszeństwo przed programami w tle.
pub(crate) fn hurry() {
    #[cfg(target_os = "windows")]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentThread() -> isize;
            fn SetThreadPriority(thread: isize, priority: i32) -> i32;
        }
        // SAFETY: pseudouchwyt bieżącego wątku; 2 to THREAD_PRIORITY_HIGHEST
        unsafe { SetThreadPriority(GetCurrentThread(), 2) };
    }
}

fn work(pool: &Pool, part: usize) {
    hurry();
    let mut seen = 0;
    loop {
        // następny pas tej samej klatki przychodzi po kilkudziesięciu µs, a budzenie trwa podobnie długo
        for _ in 0..4000 {
            if pool.turn.load(Ordering::Acquire) != seen {
                break;
            }
            std::hint::spin_loop();
        }
        let job = {
            let mut g = pool.job.lock().unwrap_or_else(|p| p.into_inner());
            while g.0 == seen {
                g = pool.wake.wait(g).unwrap_or_else(|p| p.into_inner());
            }
            seen = g.0;
            g.1
        };
        if let Some(job) = job.filter(|j| part < j.parts) {
            // SAFETY: zob. `Job`
            let run = unsafe { &*job.run };
            // panika zostawia nienarysowany pas, ale nie może zawiesić okna czekającego na ten wątek
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(part)));
            pool.left.fetch_sub(1, Ordering::Release);
        }
    }
}

/// `f(1..parts)` na pozostałych wątkach, a obok nich `own` na tym; wraca, gdy wszystkie skończą. Woła jeden wątek naraz.
pub fn run(parts: usize, f: &(dyn Fn(usize) + Sync), own: impl FnOnce()) {
    let parts = parts.min(threads());
    if parts < 2 {
        return own();
    }
    let pool = pool();
    pool.left.store(parts - 1, Ordering::Relaxed);
    // SAFETY: zmienia się tylko czas życia; poniżej czekamy, aż nikt już nie używa `f`, także po panice
    let run: *const (dyn Fn(usize) + Sync) = unsafe { std::mem::transmute(f as *const (dyn Fn(usize) + Sync)) };
    {
        let mut g = pool.job.lock().unwrap_or_else(|p| p.into_inner());
        *g = (g.0.wrapping_add(1), Some(Job { run, parts }));
        pool.turn.store(g.0, Ordering::Release);
    }
    pool.wake.notify_all();
    struct Wait<'a>(&'a AtomicUsize);
    impl Drop for Wait<'_> {
        fn drop(&mut self) {
            let mut n = 0u32;
            while self.0.load(Ordering::Acquire) > 0 {
                n += 1;
                if n < 20_000 { std::hint::spin_loop() } else { std::thread::yield_now() }
            }
        }
    }
    let _wait = Wait(&pool.left);
    own();
}
