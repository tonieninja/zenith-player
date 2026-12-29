// Zenith: wątki liczące piksele dużych klatek; między klatkami śpią. Opis w vendor/PATCHES.md.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};

/// Więcej niż cztery już nie skraca klatki, bo zostaje złożenie sceny i kopiowanie do okna.
const MOST: usize = 4;

/// Mniejszy obszar jeden wątek narysuje, zanim pozostałe się obudzą.
pub const WORTH: usize = 100_000;

/// Tyle pikseli jeden wątek maluje zwykle w 1-2 ms; każdy następny dokłada budzenie i czekanie na wolny pas.
const SHARE: usize = 400_000;

/// Tyle mikrosekund malowania przypada na wątek, żeby klatka zdążyła także na ekranie 200 Hz.
const TURN: usize = 1500;

/// Czas malowania ze wszystkich wątków od poprzedniego `needed`, w mikrosekundach, bez czekania i kopiowania do okna.
static WORK: AtomicUsize = AtomicUsize::new(0);

struct Job {
    run: *const (dyn Fn() + Sync),
    /// ilu wątków jeszcze brakuje
    free: usize,
}

// SAFETY: `run` czeka na wszystkie wątki, więc wskazywane domknięcie żyje, dopóki ktokolwiek go używa
unsafe impl Send for Job {}

#[derive(Default)]
struct Pool {
    job: Mutex<Option<Job>>,
    wake: Condvar,
    left: AtomicUsize,
}

pub fn threads() -> usize {
    static N: OnceLock<usize> = OnceLock::new();
    *N.get_or_init(|| std::thread::available_parallelism().map_or(1, |n| n.get() / 2).clamp(1, MOST))
}

/// Ile wątków maluje `area` pikseli; pytać raz na klatkę.
pub fn needed(area: usize) -> usize {
    // piksel z kilkoma warstwami gradientów trwa kilkanaście razy dłużej niż zwykły, co widać dopiero po klatce
    let last = WORK.swap(0, Ordering::Relaxed);
    let slow = if area < WORTH { 1 } else { last / TURN + 1 };
    area.div_ceil(SHARE).max(slow).clamp(1, threads())
}

/// Maluje część klatki i dolicza jej czas dla `needed`.
pub fn part(draw: impl FnOnce()) {
    let began = std::time::Instant::now();
    draw();
    WORK.fetch_add(began.elapsed().as_micros() as usize, Ordering::Relaxed);
}

fn pool() -> &'static Pool {
    static POOL: OnceLock<&'static Pool> = OnceLock::new();
    POOL.get_or_init(|| {
        let pool: &'static Pool = Box::leak(Box::default());
        for _ in 1..threads() {
            let named = std::thread::Builder::new().name("zenith-paint".into()).stack_size(256 << 10);
            named.spawn(move || work(pool)).expect("paint thread");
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

fn work(pool: &Pool) {
    hurry();
    loop {
        let mut g = pool.job.lock().unwrap_or_else(|p| p.into_inner());
        let run = loop {
            if let Some(job) = g.as_mut().filter(|j| j.free > 0) {
                job.free -= 1;
                break job.run;
            }
            g = pool.wake.wait(g).unwrap_or_else(|p| p.into_inner());
        };
        drop(g);
        // SAFETY: zob. `Job`
        let run = unsafe { &*run };
        // panika zostawia nienarysowany pas, ale nie może zawiesić okna czekającego na ten wątek
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
        pool.left.fetch_sub(1, Ordering::Release);
    }
}

/// `f` na `threads` - 1 wątkach, a obok nich `own` na tym; wraca, gdy wszystkie skończą. Woła jeden wątek naraz.
pub fn run(threads: usize, f: &(dyn Fn() + Sync), own: impl FnOnce()) {
    if threads < 2 {
        return own();
    }
    let pool = pool();
    let free = threads - 1;
    pool.left.store(free, Ordering::Relaxed);
    // SAFETY: zmienia się tylko czas życia; poniżej czekamy, aż nikt już nie używa `f`, także po panice
    let run: *const (dyn Fn() + Sync) = unsafe { std::mem::transmute(f as *const (dyn Fn() + Sync)) };
    *pool.job.lock().unwrap_or_else(|p| p.into_inner()) = Some(Job { run, free });
    (0..free).for_each(|_| pool.wake.notify_one());
    struct Wait<'a>(&'a Pool);
    impl Drop for Wait<'_> {
        fn drop(&mut self) {
            // na zajętym komputerze wątek może obudzić się dopiero po wszystkim, a klatka nie ma na co czekać
            let late = self.0.job.lock().unwrap_or_else(|p| p.into_inner()).take().map_or(0, |j| j.free);
            self.0.left.fetch_sub(late, Ordering::Relaxed);
            let mut n = 0u32;
            while self.0.left.load(Ordering::Acquire) > 0 {
                n += 1;
                if n < 20_000 { std::hint::spin_loop() } else { std::thread::yield_now() }
            }
        }
    }
    let _wait = Wait(pool);
    own();
}

#[test]
fn every_part_ends_before_the_frame_does() {
    for round in 0..2000 {
        let (began, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let part = || {
            began.fetch_add(1, Ordering::Relaxed);
            std::hint::black_box((0..round).sum::<usize>());
            done.fetch_add(1, Ordering::Relaxed);
        };
        run(1 + round % threads(), &part, || ());
        assert_eq!(began.load(Ordering::Relaxed), done.load(Ordering::Relaxed));
    }
    // po klatce z drogimi pikselami tę samą powierzchnię maluje więcej wątków
    part(|| std::thread::sleep(std::time::Duration::from_micros(TURN as u64)));
    assert!(needed(WORTH) > 1 || threads() == 1);
    assert_eq!(needed(WORTH), 1);
}
