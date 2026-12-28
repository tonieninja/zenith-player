//! Awarie kodu natywnego i zawieszenia głównego wątku; panika Rusta idzie przez `report::install_panic_hook`.

use crate::diag;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

pub const CRASH: &str = "[crash]";
pub const HANG: &str = "[hang]";
const SUMMARY: &str = "last.txt";
const DUMP: &str = "last.dmp";
const STDERR: &str = "stderr.txt";
const HUNG: &str = "hung";
/// Stderr bibliotek w C, które dostają je od rodzica; Rust po `install` pisze do STDERR.
pub const CHILD_SAID: &str = "said.txt";
// tyle zrzutów czeka na wysyłkę; starsze niż 30 dni i tak nie są potrzebne
const KEEP: usize = 5;
const MAX_AGE: Duration = Duration::from_secs(30 * 24 * 3600);

static DIR: OnceLock<PathBuf> = OnceLock::new();
static AUDIO_BEATS: AtomicU64 = AtomicU64::new(0);

/// Mikser woła to przy każdym buforze; nadzór wyjścia w `zaudio-out` sprawdza, czy licznik rośnie, gdy coś gra.
pub fn audio_beat() {
    AUDIO_BEATS.fetch_add(1, Ordering::Relaxed);
    imp::note_audio();
}

pub fn audio_beats() -> u64 {
    AUDIO_BEATS.load(Ordering::Relaxed)
}

pub fn audio_hang(stale: Duration) {
    diag::error(format!(
        "{HANG} audio output has not asked for samples for {} s",
        stale.as_secs()
    ));
    if let Some(dir) = DIR.get() {
        imp::dump_audio(&dir.join(format!("hang-{}.dmp", crate::now_secs())));
    }
}

/// Tekst składany bez alokacji: w chwili awarii sterta może być uszkodzona albo zablokowana.
struct Buf {
    b: [u8; 512],
    n: usize,
}

impl Buf {
    fn new() -> Self {
        Self { b: [0; 512], n: 0 }
    }
    fn bytes(&self) -> &[u8] {
        &self.b[..self.n]
    }
}

impl std::fmt::Write for Buf {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let take = s.len().min(self.b.len() - self.n);
        self.b[self.n..self.n + take].copy_from_slice(&s.as_bytes()[..take]);
        self.n += take;
        Ok(())
    }
}

/// Wołane w `setup`, czyli na głównym wątku, zaraz po otwarciu dziennika.
pub fn init(log_dir: &Path, closed: bool) {
    let dir = log_dir.join("crash");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    collect(&dir, closed);
    if let Err(e) = imp::install(&dir) {
        diag::warn(format!("[zenith] crash handler off: {e}"));
    }
    let _ = DIR.set(dir);
}

/// Własny podkatalog procesu pomocniczego, bo pliki okna są już otwarte.
pub fn child_dir(name: &str) -> Option<PathBuf> {
    Some(DIR.get()?.join(name))
}

pub fn init_child(dir: &Path) {
    if std::fs::create_dir_all(dir).is_ok() {
        let _ = imp::install(dir);
    }
}

/// Proces pomocniczy padł: to, co zdążył zapisać, idzie do dziennika i raportów jak awaria okna.
pub fn child_died(from: &Path, how: &str) -> Option<String> {
    let said = take_child(from, DIR.get().map(PathBuf::as_path), crate::now_secs())?;
    let name = from.file_name().unwrap_or_default().to_string_lossy();
    diag::error(format!("{CRASH} {name}: {said} ({how})"));
    Some(said)
}

/// Zwykły koniec procesu (zamknięty ręcznie, brak modelu) niczego nie zapisuje, więc nie jest awarią.
fn take_child(from: &Path, to: Option<&Path>, stamp: u64) -> Option<String> {
    let read = |name: &str| text(&from.join(name));
    let err = read(CHILD_SAID) + &read(STDERR);
    // powód jest na końcu stderr, po ostrzeżeniach bibliotek
    let skip = err.chars().count().saturating_sub(800);
    let tail: String = err.chars().skip(skip).collect();
    let said = format!("{} {tail}", read(SUMMARY)).trim().to_string();
    let dump = from.join(DUMP);
    if let Some(to) = to.filter(|_| std::fs::metadata(&dump).is_ok_and(|m| m.len() > 0)) {
        crate::minidump::clean(&dump);
        let _ = std::fs::rename(dump, to.join(format!("{stamp}.dmp")));
    }
    let _ = std::fs::remove_dir_all(from);
    (!said.is_empty()).then_some(said)
}

/// Ścieżka modułu bywa poza UTF-8, a ścisły odczyt zgubiłby wtedy całą awarię.
fn text(file: &Path) -> String {
    let raw = std::fs::read(file).unwrap_or_default();
    String::from_utf8_lossy(&raw).trim().to_string()
}

/// Po zwykłym zamknięciu zostają na stderr najwyżej ostrzeżenia, a znaczniki z `ZENITH_TRACE` to nigdy nie awaria.
fn last_words(err: &str, closed: bool) -> Option<String> {
    let said: Vec<&str> = err.lines().filter(|l| !l.starts_with("[trace ")).collect();
    let said = said.join("\n");
    let skip = said.chars().count().saturating_sub(1500);
    let tail: String = said.chars().skip(skip).collect();
    (!closed && !tail.trim().is_empty()).then_some(tail)
}

fn collect(dir: &Path, closed: bool) {
    let stamp = crate::now_secs();
    let summary = text(&dir.join(SUMMARY));
    if !summary.is_empty() {
        diag::error(format!("{CRASH} {summary}"));
        let _ = std::fs::rename(dir.join(SUMMARY), dir.join(format!("{stamp}.txt")));
        if std::fs::metadata(dir.join(DUMP)).is_ok_and(|m| m.len() > 0) {
            crate::minidump::clean(&dir.join(DUMP));
            let _ = std::fs::rename(dir.join(DUMP), dir.join(format!("{stamp}.dmp")));
        }
    }
    // Rust zapisuje tu „memory allocation … failed” i przepełnienie stosu tuż przed abort, którego nie da się złapać;
    // na Linuksie biblioteki piszą tu też zwykłe ostrzeżenia, więc bez sygnału to nie awaria
    let calm = closed || (cfg!(target_os = "linux") && summary.is_empty());
    if let Some(tail) = last_words(&text(&dir.join(STDERR)), calm) {
        diag::error(format!("{CRASH} stderr of the previous run: {tail}"));
    }
    if hung(dir, closed) {
        diag::error(format!(
            "{HANG} the previous run ended while the window was not responding"
        ));
    }
    prune(dir);
}

/// Do 5.0.2 instalator .deb i .rpm czekał na hasło w już zamkniętym programie i zostawiał ten znacznik.
fn hung(dir: &Path, closed: bool) -> bool {
    std::fs::remove_file(dir.join(HUNG)).is_ok() && !closed
}

fn prune(dir: &Path) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut old: Vec<(std::time::SystemTime, PathBuf)> = read
        .flatten()
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|x| x == "dmp" || x == "txt")
        })
        .filter(|e| ![SUMMARY, DUMP, STDERR].contains(&e.file_name().to_string_lossy().as_ref()))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    old.sort_by_key(|e| std::cmp::Reverse(e.0));
    let now = std::time::SystemTime::now();
    for (i, (t, p)) in old.iter().enumerate() {
        let stale = now.duration_since(*t).is_ok_and(|age| age > MAX_AGE);
        // .txt i .dmp jednej awarii liczą się razem
        if i >= KEEP * 2 || stale {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Pilnuje głównego wątku: `post` ma wykonać zamknięcie na nim i zwrócić false, gdy aplikacja się kończy.
pub fn watch_main(post: impl Fn(Box<dyn FnOnce() + Send>) -> bool + Send + 'static) {
    let tick = Duration::from_secs(5);
    let limit = Duration::from_secs(10);
    let _ = std::thread::Builder::new()
        .name("zenith-watchdog".into())
        .spawn(move || {
            #[cfg(windows)]
            let post = {
                let low = std::cell::Cell::new(false);
                move |f| {
                    note_memory(&low);
                    post(f)
                }
            };
            watch(post, tick, limit, on_hang, on_back)
        });
}

/// Nieudany przydział kończy proces bez słowa, więc raport ma mieć w dzienniku, czy pamięć zajął Zenith.
#[cfg(windows)]
fn note_memory(low: &std::cell::Cell<bool>) {
    let (left, used) = imp::memory();
    let was = low.replace(running_out(left, low.get()));
    if low.get() && !was {
        diag::warn(format!(
            "[zenith] the computer is running out of memory: {} MB left, Zenith holds {} MB",
            left >> 20,
            used >> 20
        ));
    }
}

/// Koniec niedoboru jest wyżej niż początek, inaczej wpis wracałby co kilka sekund.
#[cfg(windows)]
fn running_out(left: u64, was: bool) -> bool {
    left < if was { 1 << 30 } else { 512 << 20 }
}

fn on_hang(stale: Duration) {
    diag::error(format!(
        "{HANG} main thread has not responded for {} s{}",
        stale.as_secs(),
        imp::main_stack()
    ));
    if let Some(dir) = DIR.get() {
        let _ = std::fs::write(dir.join(HUNG), b"");
        imp::dump_main(&dir.join(format!("hang-{}.dmp", crate::now_secs())));
    }
}

fn on_back(stale: Duration) {
    diag::warn(format!(
        "{HANG} main thread is back after {:.1} s",
        stale.as_secs_f64()
    ));
    if let Some(dir) = DIR.get() {
        let _ = std::fs::remove_file(dir.join(HUNG));
    }
}

fn watch(
    post: impl Fn(Box<dyn FnOnce() + Send>) -> bool,
    tick: Duration,
    limit: Duration,
    hang: impl Fn(Duration),
    back: impl Fn(Duration),
) {
    let start = Instant::now();
    let ms = move || start.elapsed().as_millis() as u64;
    let beat = Arc::new(AtomicU64::new(ms()));
    let mut hung: Option<u64> = None;
    loop {
        let sent = Instant::now();
        let b = beat.clone();
        if !post(Box::new(move || b.store(ms(), Ordering::Relaxed))) {
            return;
        }
        std::thread::sleep(tick);
        // uśpienie, App Nap albo brak procesora zatrzymały cały program: tak długa runda sama wygląda na zawieszenie
        if sent.elapsed() >= limit {
            if hung.is_none() {
                beat.store(ms(), Ordering::Relaxed);
            }
            continue;
        }
        let last = beat.load(Ordering::Relaxed);
        let stale = Duration::from_millis(ms().saturating_sub(last));
        match hung {
            None if stale >= limit => {
                hung = Some(last);
                hang(stale);
            }
            Some(before) if stale < limit => {
                hung = None;
                back(Duration::from_millis(last.saturating_sub(before)));
            }
            _ => {}
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::{Buf, DUMP, STDERR, SUMMARY};
    use std::ffi::c_void;
    use std::fmt::Write as _;
    use std::fs::File;
    use std::io::Write as _;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering::SeqCst};
    use std::sync::{Arc, OnceLock};
    use std::time::Duration;
    use windows_sys::Win32::Foundation::{
        CloseHandle, BOOL, EXCEPTION_ACCESS_VIOLATION, HANDLE, HMODULE,
    };
    use windows_sys::Win32::System::Console::{SetStdHandle, STD_ERROR_HANDLE};
    use windows_sys::Win32::System::Diagnostics::Debug::{
        IncludeThreadCallback, MiniDumpFilterModulePaths, SetUnhandledExceptionFilter,
        EXCEPTION_POINTERS, MINIDUMP_CALLBACK_INFORMATION, MINIDUMP_CALLBACK_INPUT,
        MINIDUMP_CALLBACK_OUTPUT, MINIDUMP_EXCEPTION_INFORMATION, MINIDUMP_TYPE,
        MINIDUMP_USER_STREAM_INFORMATION,
    };
    use windows_sys::Win32::System::LibraryLoader::{
        GetModuleFileNameW, GetModuleHandleExW, GetProcAddress, LoadLibraryW,
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    };
    use windows_sys::Win32::System::Threading::{
        CreateEventW, GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId, OpenThread,
        ResumeThread, SetEvent, WaitForSingleObject, INFINITE, THREAD_SUSPEND_RESUME,
    };

    struct Files {
        summary: File,
        dump: File,
        go: usize,
        done: usize,
    }

    static FILES: OnceLock<Files> = OnceLock::new();
    static FIRED: AtomicBool = AtomicBool::new(false);
    static POINTERS: AtomicPtr<EXCEPTION_POINTERS> = AtomicPtr::new(std::ptr::null_mut());
    static CRASHED: AtomicU32 = AtomicU32::new(0);
    static MAIN: AtomicU32 = AtomicU32::new(0);
    static AUDIO: AtomicU32 = AtomicU32::new(0);

    pub fn note_audio() {
        // SAFETY: GetCurrentThreadId nie ma warunków wstępnych
        AUDIO.store(
            unsafe { GetCurrentThreadId() },
            std::sync::atomic::Ordering::Relaxed,
        );
    }

    pub fn install(dir: &Path) -> Result<(), String> {
        let open = |name: &str| File::create(dir.join(name)).map_err(|e| format!("{name}: {e}"));
        let (summary, dump) = (open(SUMMARY)?, open(DUMP)?);
        // okno bez konsoli nie ma stderr, więc nic tu nie ginie, a przed abort Rust pisze właśnie tam
        if !cfg!(debug_assertions) {
            if let Ok(err) = open(STDERR) {
                // SAFETY: uchwyt pliku celowo wycieka (forget niżej), więc zostaje otwarty do końca procesu
                unsafe { SetStdHandle(STD_ERROR_HANDLE, err.as_raw_handle() as HANDLE) };
                std::mem::forget(err);
            }
        }
        // SAFETY: zdarzenia bez nazwy i atrybutów; uchwyty żyją do końca procesu
        let (go, done) = unsafe {
            (
                CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()),
                CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()),
            )
        };
        if go.is_null() || done.is_null() {
            return Err("CreateEventW".into());
        }
        let files = Files {
            summary,
            dump,
            go: go as usize,
            done: done as usize,
        };
        FILES
            .set(files)
            .map_err(|_| "installed twice".to_string())?;
        // SAFETY: GetCurrentThreadId nie ma warunków wstępnych
        MAIN.store(unsafe { GetCurrentThreadId() }, SeqCst);
        // zrzut pisze osobny wątek z własnym stosem: wątek, który padł, może mieć przepełniony stos
        std::thread::Builder::new()
            .name("zenith-crash".into())
            .spawn(writer)
            .map_err(|e| e.to_string())?;
        // SAFETY: filter ma sygnaturę LPTOP_LEVEL_EXCEPTION_FILTER, a FILES i wątek zrzutu są już gotowe
        unsafe { SetUnhandledExceptionFilter(Some(filter)) };
        Ok(())
    }

    unsafe extern "system" fn filter(info: *const EXCEPTION_POINTERS) -> i32 {
        let Some(f) = FILES.get() else { return 0 };
        if FIRED.swap(true, SeqCst) {
            return 0;
        }
        POINTERS.store(info as *mut _, SeqCst);
        CRASHED.store(GetCurrentThreadId(), SeqCst);
        SetEvent(f.go as HANDLE);
        WaitForSingleObject(f.done as HANDLE, 15_000);
        // dalej system: raport WER i koniec procesu jak bez nas
        0
    }

    fn writer() {
        let Some(f) = FILES.get() else { return };
        // SAFETY: zdarzenie z install, nigdy niezamykane
        unsafe { WaitForSingleObject(f.go as HANDLE, INFINITE) };
        let info = POINTERS.load(SeqCst);
        let tid = CRASHED.load(SeqCst);
        let mut b = Buf::new();
        // SAFETY: wskaźnik od systemu, ważny, dopóki filtr czeka na `done`
        unsafe { describe(&mut b, info, tid) };
        let _ = (&f.summary).write_all(b.bytes());
        let _ = (&f.summary).flush();
        let ex = MINIDUMP_EXCEPTION_INFORMATION {
            ThreadId: tid,
            ExceptionPointers: info as *mut _,
            ClientPointers: 0,
        };
        write_dump(&f.dump, tid, &ex);
        // SAFETY: zdarzenie z install, nigdy niezamykane
        unsafe { SetEvent(f.done as HANDLE) };
    }

    unsafe fn describe(b: &mut Buf, info: *const EXCEPTION_POINTERS, tid: u32) {
        let rec = &*(*info).ExceptionRecord;
        let _ = write!(b, "native exception 0x{:08X} at ", rec.ExceptionCode as u32);
        module(b, rec.ExceptionAddress as usize);
        if rec.ExceptionCode == EXCEPTION_ACCESS_VIOLATION && rec.NumberParameters >= 2 {
            let kind = match rec.ExceptionInformation[0] {
                0 => "reading",
                1 => "writing",
                8 => "executing",
                _ => "touching",
            };
            let _ = write!(b, ", {kind} 0x{:X}", rec.ExceptionInformation[1]);
        }
        let main = if tid == MAIN.load(SeqCst) {
            " (main)"
        } else {
            ""
        };
        let _ = write!(b, ", thread {tid}{main}, {}", env!("CARGO_PKG_VERSION"));
    }

    /// `nazwa.dll+0x1234`, bez katalogu, bo ścieżka niesie nazwę użytkownika.
    fn module(b: &mut Buf, addr: usize) {
        let mut h: HMODULE = std::ptr::null_mut();
        let flags =
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
        let mut name = [0u16; 260];
        // SAFETY: bufor na stosie z podaną długością, uchwyt bez zmiany licznika
        let len = unsafe {
            if GetModuleHandleExW(flags, addr as *const u16, &mut h) == 0 {
                0
            } else {
                GetModuleFileNameW(h, name.as_mut_ptr(), name.len() as u32) as usize
            }
        };
        if len == 0 {
            let _ = write!(b, "0x{addr:X}");
            return;
        }
        let name = &name[..len];
        let file = name
            .rsplit(|&c| c == u16::from(b'\\') || c == u16::from(b'/'))
            .next()
            .unwrap_or(name);
        for c in char::decode_utf16(file.iter().copied()) {
            let _ = b.write_char(c.unwrap_or('?'));
        }
        let _ = write!(b, "+0x{:X}", addr - h as usize);
    }

    type DumpFn = unsafe extern "system" fn(
        HANDLE,
        u32,
        HANDLE,
        MINIDUMP_TYPE,
        *const MINIDUMP_EXCEPTION_INFORMATION,
        *const MINIDUMP_USER_STREAM_INFORMATION,
        *const MINIDUMP_CALLBACK_INFORMATION,
    ) -> BOOL;

    unsafe extern "system" fn only_thread(
        param: *mut c_void,
        input: *const MINIDUMP_CALLBACK_INPUT,
        _out: *mut MINIDUMP_CALLBACK_OUTPUT,
    ) -> BOOL {
        if (*input).CallbackType as i32 == IncludeThreadCallback {
            return BOOL::from((*input).Anonymous.IncludeThread.ThreadId == param as usize as u32);
        }
        1
    }

    /// dbghelp wstrzymuje wątek `tid` i czeka bez końca, gdy ten trzyma blokadę sterty albo bibliotek: chwilowe
    /// zacięcie okna zostawało na stałe. Po 3 s puszczamy go; true w wyniku kończy pilnowanie.
    fn guard(tid: u32) -> std::io::Result<Arc<AtomicBool>> {
        let done = Arc::new(AtomicBool::new(false));
        let (seen, (up, ready)) = (done.clone(), std::sync::mpsc::channel());
        let watch = move || {
            // SAFETY: tid to wątek tego procesu, a pusty uchwyt daje tylko błąd w wywołaniach niżej
            let h = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, tid) };
            let _ = up.send(());
            let mut waited = 0;
            // bez alokacji, bo sterta bywa teraz zablokowana
            while !seen.load(SeqCst) {
                std::thread::sleep(Duration::from_millis(100));
                waited += 1;
                if waited > 30 {
                    // SAFETY: h jest ważny do CloseHandle niżej, a niewstrzymanego wątku to nie rusza
                    unsafe { ResumeThread(h) };
                }
            }
            // SAFETY: h z OpenThread wyżej, zamykany raz
            unsafe { CloseHandle(h) };
        };
        std::thread::Builder::new().spawn(watch)?;
        // wstrzymany wątek z blokadą bibliotek nie dałby strażnikowi nawet ruszyć
        let _ = ready.recv();
        Ok(done)
    }

    /// Zrzut samego wątku `tid` z listą modułów; dbghelp ładowany dopiero teraz, żeby nie zajmował pamięci.
    fn write_dump(file: &File, tid: u32, ex: *const MINIDUMP_EXCEPTION_INFORMATION) -> bool {
        // SAFETY: nazwy z literałów zakończonych zerem; sygnatura zgodna z dokumentacją MiniDumpWriteDump
        unsafe {
            let lib = LoadLibraryW(windows_sys::w!("dbghelp.dll"));
            if lib.is_null() {
                return false;
            }
            let Some(p) = GetProcAddress(lib, windows_sys::s!("MiniDumpWriteDump")) else {
                return false;
            };
            let dump: DumpFn = std::mem::transmute(p);
            let cb = MINIDUMP_CALLBACK_INFORMATION {
                CallbackRoutine: Some(only_thread),
                CallbackParam: tid as usize as *mut c_void,
            };
            // po awarii wątek i tak stoi w filtrze, który sam przestaje czekać
            let done = match ex.is_null().then(|| guard(tid)) {
                Some(Err(_)) => return false,
                g => g.and_then(Result::ok),
            };
            let ok = dump(
                GetCurrentProcess(),
                GetCurrentProcessId(),
                file.as_raw_handle() as HANDLE,
                // w ścieżce programu jest nazwa konta Windows
                MiniDumpFilterModulePaths,
                ex,
                std::ptr::null(),
                &cb,
            ) != 0;
            if let Some(d) = done {
                d.store(true, SeqCst);
            }
            ok
        }
    }

    pub fn main_stack() -> &'static str {
        ""
    }

    /// Ile bajtów system może jeszcze przydzielić i ile przydzielił temu procesowi.
    pub fn memory() -> (u64, u64) {
        use windows_sys::Win32::System::ProcessStatus::*;
        use windows_sys::Win32::System::SystemInformation::*;
        // SAFETY: obie struktury to same liczby, a ich rozmiar trafia do pola, z którego czyta go system
        unsafe {
            let mut s: MEMORYSTATUSEX = std::mem::zeroed();
            s.dwLength = size_of_val(&s) as u32;
            let mut p: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
            p.cb = size_of_val(&p) as u32;
            let known = GlobalMemoryStatusEx(&mut s) != 0;
            K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut p).cast(), p.cb);
            (
                if known { s.ullAvailPageFile } else { u64::MAX },
                p.PrivateUsage as u64,
            )
        }
    }

    pub fn dump_main(path: &Path) {
        dump_tid(path, MAIN.load(SeqCst));
    }

    pub fn dump_audio(path: &Path) {
        dump_tid(path, AUDIO.load(SeqCst));
    }

    fn dump_tid(path: &Path, tid: u32) {
        if tid == 0 {
            return;
        }
        if let Ok(f) = File::create(path) {
            let done = write_dump(&f, tid, std::ptr::null());
            drop(f);
            if done {
                crate::minidump::clean(path);
            } else {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    #[cfg(test)]
    pub fn dump_thread(path: &Path, tid: u32) -> bool {
        dump_tid(path, tid);
        path.exists()
    }

    #[cfg(test)]
    pub fn describe_for_test(code: i32, addr: usize, params: &[usize]) -> String {
        use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, EXCEPTION_RECORD};
        // SAFETY: struktura C z liczb i wskaźników, dla której same zera są poprawną wartością
        let mut rec: EXCEPTION_RECORD = unsafe { std::mem::zeroed() };
        rec.ExceptionCode = code;
        rec.ExceptionAddress = addr as *mut c_void;
        rec.NumberParameters = params.len() as u32;
        rec.ExceptionInformation[..params.len()].copy_from_slice(params);
        // SAFETY: struktura C z liczb, dla której same zera są poprawną wartością
        let mut ctx: CONTEXT = unsafe { std::mem::zeroed() };
        let info = EXCEPTION_POINTERS {
            ExceptionRecord: &mut rec,
            ContextRecord: &mut ctx,
        };
        let mut b = Buf::new();
        // SAFETY: info wskazuje na rec i ctx z tej ramki, żywe do końca wywołania
        unsafe { describe(&mut b, &info, 7) };
        String::from_utf8_lossy(b.bytes()).into_owned()
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{Buf, STDERR, SUMMARY};
    use std::ffi::{c_int, c_void, CStr};
    use std::fmt::Write as _;
    use std::os::fd::{AsRawFd, IntoRawFd};
    use std::path::Path;
    use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering::SeqCst};
    use std::sync::OnceLock;

    const SIGNALS: [c_int; 5] = [
        libc::SIGSEGV,
        libc::SIGBUS,
        libc::SIGILL,
        libc::SIGFPE,
        libc::SIGABRT,
    ];
    static FD: AtomicI32 = AtomicI32::new(-1);
    static OLD: OnceLock<[libc::sigaction; 5]> = OnceLock::new();
    static MAIN: AtomicI32 = AtomicI32::new(0);
    static CALLS: [AtomicUsize; 24] = [const { AtomicUsize::new(0) }; 24];
    static GOT: AtomicUsize = AtomicUsize::new(0);

    /// Sygnał, na który główny wątek sam spisuje, gdzie stoi; SIGUSR1 i SIGUSR2 bywają zajęte przez biblioteki.
    fn ask() -> c_int {
        libc::SIGRTMIN() + 7
    }

    pub fn install(dir: &Path) -> Result<(), String> {
        let f = std::fs::File::create(dir.join(SUMMARY)).map_err(|e| e.to_string())?;
        FD.store(f.into_raw_fd(), SeqCst);
        // SAFETY: podmienia tylko deskryptor 2; uruchomiony w terminalu pisze dalej do terminala
        if unsafe { libc::isatty(2) } == 0 {
            let said = std::fs::File::create(dir.join(STDERR)).map_err(|e| e.to_string())?;
            // SAFETY: said jest otwarty do końca bloku, a dup2 robi własną kopię
            unsafe { libc::dup2(said.as_raw_fd(), 2) };
        }
        // SAFETY: zerowa struktura to poprawny sigaction; poprzednie akcje zapisane przed podmianą
        unsafe {
            let mut old: [libc::sigaction; 5] = std::mem::zeroed();
            let mut act: libc::sigaction = std::mem::zeroed();
            act.sa_sigaction = on_signal as *const () as usize;
            // pierwsze wywołanie wczytuje libgcc_s, a w handlerze nie wolno już alokować
            libc::backtrace([std::ptr::null_mut(); 1].as_mut_ptr(), 1);
            for (i, &s) in SIGNALS.iter().enumerate() {
                libc::sigaction(s, std::ptr::null(), &mut old[i]);
            }
            let _ = OLD.set(old);
            for &s in &SIGNALS {
                // zapasowy stos wątków Rusta jest na przepełnienie; na spis wywołań po abort ma za mało miejsca
                let spare = if s == libc::SIGABRT {
                    0
                } else {
                    libc::SA_ONSTACK
                };
                act.sa_flags = libc::SA_SIGINFO | spare;
                libc::sigaction(s, &act, std::ptr::null_mut());
            }
        }
        listen();
        Ok(())
    }

    /// Od teraz `main_stack` pyta wątek, który to wywołał.
    pub fn listen() {
        // SAFETY: zerowa struktura to poprawny sigaction, a handler żyje przez cały program
        unsafe {
            let mut act: libc::sigaction = std::mem::zeroed();
            act.sa_sigaction = on_ask as *const () as usize;
            act.sa_flags = libc::SA_SIGINFO | libc::SA_RESTART;
            libc::backtrace([std::ptr::null_mut(); 1].as_mut_ptr(), 1);
            libc::sigaction(ask(), &act, std::ptr::null_mut());
            MAIN.store(libc::syscall(libc::SYS_gettid) as i32, SeqCst);
        }
    }

    extern "C" fn on_ask(_: c_int, _: *mut libc::siginfo_t, ctx: *mut c_void) {
        let mut calls = [std::ptr::null_mut(); CALLS.len()];
        // SAFETY: errno wraca do przerwanego kodu, a backtrace wczytało swoją bibliotekę już w install
        unsafe {
            let errno = *libc::__errno_location();
            let n = libc::backtrace(calls.as_mut_ptr(), calls.len() as c_int).max(0) as usize;
            let at = pc(ctx);
            let from = calls[..n].iter().position(|&c| c as usize == at);
            let calls = &calls[from.unwrap_or(0)..n];
            for (to, c) in CALLS.iter().zip(calls) {
                to.store(*c as usize, SeqCst);
            }
            GOT.store(calls.len(), SeqCst);
            *libc::__errno_location() = errno;
        }
    }

    /// Gdzie stoi główny wątek, od miejsca w górę, np. „ at libwayland.client.so.0+0x… < zenith+0x…”.
    pub fn main_stack() -> String {
        GOT.store(0, SeqCst);
        // SAFETY: sygnał ma swój handler od install i idzie do wątku tego procesu
        unsafe { libc::syscall(libc::SYS_tgkill, libc::getpid(), MAIN.load(SeqCst), ask()) };
        for _ in 0..50 {
            if GOT.load(SeqCst) > 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let mut b = Buf::new();
        for c in &CALLS[..GOT.load(SeqCst)] {
            let _ = b.write_str(if b.n == 0 { " at " } else { " < " });
            // SAFETY: dladdr przyjmuje każdy adres
            unsafe { module(&mut b, c.load(SeqCst)) };
        }
        plain(&mut b);
        String::from_utf8_lossy(b.bytes()).into_owned()
    }

    extern "C" fn on_signal(sig: c_int, info: *mut libc::siginfo_t, ctx: *mut c_void) {
        let mut b = Buf::new();
        // SAFETY: jądro podaje poprawne info i kontekst dla SA_SIGINFO
        unsafe {
            let _ = write!(b, "signal {sig} at ");
            module(&mut b, pc(ctx));
            let _ = write!(
                b,
                ", address 0x{:X}, {}",
                (*info).si_addr() as usize,
                env!("CARGO_PKG_VERSION")
            );
            let outside = (*info).si_code <= 0 && (*info).si_pid() != libc::getpid();
            if outside {
                sender(&mut b, (*info).si_pid());
            }
            libc::write(FD.load(SeqCst), b.bytes().as_ptr().cast(), b.n);
            // poprzednia akcja dostaje ten sam sygnał przy powtórzeniu instrukcji albo w abort()
            if let (Some(old), Some(i)) = (OLD.get(), SIGNALS.iter().position(|&s| s == sig)) {
                libc::sigaction(sig, &old[i], std::ptr::null_mut());
            }
            // miejsce abort leży zawsze w libc, więc winną bibliotekę zdradzają dopiero wywołujący
            if sig == libc::SIGABRT {
                let b = callers(pc(ctx));
                libc::write(FD.load(SeqCst), b.bytes().as_ptr().cast(), b.n);
            }
            // sygnał od innego programu nie powtórzy się sam, a miał zamknąć ten proces
            if outside {
                libc::raise(sig);
            }
        }
    }

    /// Nazwa wątku i adresy wywołujących, od miejsca sygnału w górę.
    unsafe fn callers(at: usize) -> Buf {
        let (mut b, mut name) = (Buf::new(), [0u8; 16]);
        libc::prctl(libc::PR_GET_NAME, name.as_mut_ptr());
        let name = CStr::from_ptr(name.as_ptr().cast()).to_bytes();
        let _ = write!(b, ", thread {}", String::from_utf8_lossy(name));
        let mut calls = [std::ptr::null_mut(); 24];
        let n = libc::backtrace(calls.as_mut_ptr(), calls.len() as c_int).max(0) as usize;
        let from = calls[..n].iter().position(|&c| c as usize == at);
        for &c in &calls[from.map_or(0, |i| i + 1)..n] {
            let _ = b.write_str(" < ");
            module(&mut b, c as usize);
        }
        plain(&mut b);
        b
    }

    /// Nazwa z „-” albo „_” wygląda dla crash_send jak ID filmu i w raporcie zostałoby z niej <id>.
    fn plain(b: &mut Buf) {
        for c in &mut b.b[..b.n] {
            if matches!(*c, b'-' | b'_') {
                *c = b'.';
            }
        }
    }

    /// Kto wysłał sygnał, np. menedżer okien zamykający okno, które nie odpowiada.
    unsafe fn sender(b: &mut Buf, pid: libc::pid_t) {
        let (mut path, mut name) = (Buf::new(), [0u8; 16]);
        let _ = write!(path, "/proc/{pid}/comm\0");
        let fd = libc::open(path.b.as_ptr().cast(), libc::O_RDONLY);
        let n = libc::read(fd, name.as_mut_ptr().cast(), name.len()).max(0) as usize;
        let name = std::str::from_utf8(&name[..n]).unwrap_or_default().trim();
        let _ = write!(b, ", sent by {}", if name.is_empty() { "?" } else { name });
    }

    unsafe fn pc(ctx: *mut c_void) -> usize {
        let uc = ctx as *const libc::ucontext_t;
        #[cfg(target_arch = "x86_64")]
        return (*uc).uc_mcontext.gregs[libc::REG_RIP as usize] as usize;
        #[cfg(target_arch = "aarch64")]
        return (*uc).uc_mcontext.pc as usize;
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        {
            let _ = uc;
            0
        }
    }

    unsafe fn module(b: &mut Buf, addr: usize) {
        let mut info: libc::Dl_info = std::mem::zeroed();
        if addr == 0
            || libc::dladdr(addr as *const c_void, &mut info) == 0
            || info.dli_fname.is_null()
        {
            let _ = write!(b, "0x{addr:X}");
            return;
        }
        let path = CStr::from_ptr(info.dli_fname).to_bytes();
        let file = path.rsplit(|&c| c == b'/').next().unwrap_or(path);
        let _ = write!(
            b,
            "{}+0x{:X}",
            String::from_utf8_lossy(file),
            addr - info.dli_fbase as usize
        );
    }

    pub fn dump_main(_path: &Path) {}
    pub fn dump_audio(_path: &Path) {}
    pub fn note_audio() {}
}

// macOS łapie tylko panikę i zawieszenia; handler sygnałów jak na Linuksie, gdy będzie Mac do prób
#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    pub fn install(_dir: &std::path::Path) -> Result<(), String> {
        Ok(())
    }
    pub fn main_stack() -> &'static str {
        ""
    }
    pub fn dump_main(_path: &std::path::Path) {}
    pub fn dump_audio(_path: &std::path::Path) {}
    pub fn note_audio() {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Mutex;

    const EMPTY_DUMP: &[u8] = b"MDMP\0\0\0\0\0\0\0\0\0\0\0\0";

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("zenith-crash-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(windows)]
    #[test]
    fn little_memory_is_told_once_until_it_comes_back() {
        let gb = 1 << 30;
        assert!(running_out(gb / 4, false) && !running_out(gb * 3 / 4, false));
        assert!(running_out(gb * 3 / 4, true) && !running_out(gb, true));
        let (left, used) = imp::memory();
        assert!(left > 0 && left < u64::MAX && used > 0 && used < 64 * gb);
    }

    #[test]
    fn a_summary_cut_in_the_middle_of_a_letter_is_still_kept() {
        let dir = tmp("cut");
        std::fs::write(dir.join(SUMMARY), b"at C:\\mu\xc5").unwrap();
        collect(&dir, false);
        assert!(!dir.join(SUMMARY).exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_run_that_closed_or_was_only_measured_is_not_a_crash() {
        let abort = "memory allocation of 8 bytes failed";
        assert_eq!(last_words(abort, false).as_deref(), Some(abort));
        assert_eq!(last_words(abort, true), None);
        assert_eq!(
            last_words("[trace 12] play\n[trace 40] first sample", false),
            None
        );
        let both = format!("[trace 12] play\n{abort}");
        assert_eq!(last_words(&both, false).as_deref(), Some(abort));
    }

    #[test]
    #[ignore = "crashes on purpose; started by the test below"]
    fn a_child_that_crashes() {
        init_child(Path::new(&std::env::var("ZENITH_TEST_TRACE").unwrap()));
        eprintln!("adapter lost");
        // SAFETY: celowo zły adres, proces ma się na nim skończyć
        unsafe { std::hint::black_box(std::ptr::dangling_mut::<u8>()).write_volatile(1) };
    }

    #[test]
    fn a_crashed_child_leaves_the_place_and_its_last_words() {
        let dir = std::env::temp_dir().join(format!("zenith-child-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ok = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--nocapture", "a_child_that_crashes"])
            .env("ZENITH_TEST_TRACE", &dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::fs::File::create(dir.join(CHILD_SAID)).unwrap())
            .status()
            .unwrap();
        let said = take_child(&dir, None, 7).unwrap();
        assert!(!ok.success());
        assert!(
            said.contains(" at ") && said.contains("adapter lost"),
            "{said}"
        );
    }

    #[test]
    fn a_helper_that_crashed_leaves_its_words_and_dump_and_a_closed_one_nothing() {
        let to = tmp("helper");
        let from = to.join("karaoke");
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join(SUMMARY), "").unwrap();
        assert_eq!(take_child(&from, Some(&to), 7), None);
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join(SUMMARY), "exception at onnxruntime.dll+0x1").unwrap();
        std::fs::write(from.join(DUMP), EMPTY_DUMP).unwrap();
        let said = take_child(&from, Some(&to), 7).unwrap();
        assert_eq!(said, "exception at onnxruntime.dll+0x1");
        assert!(to.join("7.dmp").exists() && !from.exists());
        let _ = std::fs::remove_dir_all(to);
    }

    #[test]
    fn the_text_buffer_cuts_instead_of_allocating() {
        let mut b = Buf::new();
        let _ = write!(b, "{}", "x".repeat(600));
        assert_eq!(b.bytes().len(), 512);
    }

    #[test]
    fn a_stuck_main_thread_is_reported_once_and_its_return_too() {
        let ran = Arc::new(Mutex::new(Vec::<String>::new()));
        let posts = Arc::new(AtomicUsize::new(0));
        let (r1, r2, p) = (ran.clone(), ran.clone(), posts.clone());
        // pierwsze 6 rund główny wątek stoi, potem odpowiada, po 10 rundach aplikacja się kończy
        let post = move |f: Box<dyn FnOnce() + Send>| {
            let n = p.fetch_add(1, Ordering::SeqCst);
            if n >= 6 {
                f();
            }
            n < 10
        };
        watch(
            post,
            Duration::from_millis(40),
            Duration::from_millis(130),
            move |_| r1.lock().unwrap().push("hang".into()),
            move |_| r2.lock().unwrap().push("back".into()),
        );
        assert_eq!(*ran.lock().unwrap(), ["hang", "back"]);
    }

    #[test]
    fn a_program_that_slept_as_a_whole_is_not_a_hang() {
        let posts = AtomicUsize::new(0);
        // główny wątek odpowiada od razu, a potem 60 ms nie działa nic, jak po zamknięciu laptopa
        let post = move |f: Box<dyn FnOnce() + Send>| {
            f();
            std::thread::sleep(Duration::from_millis(60));
            posts.fetch_add(1, Ordering::SeqCst) < 3
        };
        let (tick, limit) = (Duration::from_millis(40), Duration::from_millis(80));
        watch(post, tick, limit, |s| panic!("{s:?}"), |_| ());
    }

    #[test]
    fn the_previous_crash_lands_in_the_log_and_waits_for_sending() {
        let dir = tmp("collect");
        std::fs::write(
            dir.join(SUMMARY),
            "native exception 0xC0000005 at x.dll+0x10",
        )
        .unwrap();
        std::fs::write(dir.join(DUMP), EMPTY_DUMP).unwrap();
        std::fs::write(dir.join(STDERR), "memory allocation of 99 bytes failed\n").unwrap();
        std::fs::write(dir.join(HUNG), b"").unwrap();
        collect(&dir, false);
        let log: Vec<String> = diag::diag_logs(None)
            .iter()
            .map(|e| e.msg().to_string())
            .collect();
        assert!(log
            .iter()
            .any(|m| m == "[crash] native exception 0xC0000005 at x.dll+0x10"));
        assert!(log
            .iter()
            .any(|m| m.contains("memory allocation of 99 bytes failed")));
        assert!(log.iter().any(|m| m.starts_with("[hang] the previous run")));
        let names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            names.iter().any(|n| n.ends_with(".dmp") && n != DUMP),
            "{names:?}"
        );
        assert!(
            !names.iter().any(|n| n == HUNG || n == SUMMARY),
            "{names:?}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_stuck_window_thread_says_where_it_stands() {
        imp::listen();
        // wątek tego testu gra główny: czeka w libc, a pyta go drugi
        let asked = std::thread::spawn(imp::main_stack);
        while !asked.is_finished() {
            std::thread::sleep(Duration::from_millis(200));
        }
        let at = asked.join().unwrap();
        assert!(at.starts_with(" at ") && at.contains("+0x"), "{at}");
        assert!(at.contains(" < "), "{at}");
    }

    #[test]
    fn a_marker_left_after_closing_is_not_a_hang() {
        let dir = tmp("hung");
        for (closed, told) in [(false, true), (true, false)] {
            std::fs::write(dir.join(HUNG), b"").unwrap();
            assert_eq!(hung(&dir, closed), told);
            assert!(!dir.join(HUNG).exists());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_the_newest_dumps_are_kept() {
        let dir = tmp("prune");
        for i in 0..8 {
            std::fs::write(dir.join(format!("{i}.dmp")), b"x").unwrap();
            std::fs::write(dir.join(format!("{i}.txt")), b"x").unwrap();
        }
        prune(&dir);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), KEEP * 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn an_access_violation_names_the_module_and_the_address() {
        let here = an_access_violation_names_the_module_and_the_address as *const () as usize;
        let s = imp::describe_for_test(0xC000_0005_u32 as i32, here, &[1, 0x10]);
        assert!(s.starts_with("native exception 0xC0000005 at "), "{s}");
        assert!(s.contains(".exe+0x"), "{s}");
        assert!(s.contains(", writing 0x10, thread 7"), "{s}");
        assert!(!s.contains('\\'), "{s}");
    }

    #[cfg(windows)]
    #[test]
    fn a_dump_of_one_thread_is_a_minidump_without_its_variables() {
        let secret = std::hint::black_box(*b"kanarek-na-stosie-tego-watku-123");
        let dir = tmp("dump");
        let path = dir.join("t.dmp");
        // SAFETY: GetCurrentThreadId nie ma warunków wstępnych
        let tid = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
        // własny wątek nie może zrzucać samego siebie w trakcie, więc robi to drugi
        let p = path.clone();
        assert!(std::thread::spawn(move || imp::dump_thread(&p, tid))
            .join()
            .unwrap());
        let dump = std::fs::read(&path).unwrap();
        assert_eq!(&dump[..4], b"MDMP");
        let leaked = dump.windows(16).any(|w| w == &secret[..16]);
        assert!(!leaked, "the stack kept its values");
        let folder: Vec<u8> = r":\".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(!dump.windows(folder.len()).any(|w| w == folder));
        std::hint::black_box(&secret);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "holds the heap of its process; started by the test below"]
    fn a_child_dumps_a_thread_that_allocates() {
        // SAFETY: GetCurrentThreadId nie ma warunków wstępnych
        let tid = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
        let path = PathBuf::from(std::env::var("ZENITH_TEST_TRACE").unwrap());
        let dump = std::thread::spawn(move || (0..3).all(|_| imp::dump_thread(&path, tid)));
        let mut keep = vec![Vec::new(); 40];
        for i in 0.. {
            keep[i * 7 % 40] = vec![1u8; 20_000 + i * 7919 % 200_000];
            if dump.is_finished() {
                break;
            }
        }
        assert!(dump.join().unwrap());
    }

    #[cfg(windows)]
    #[test]
    fn a_dump_does_not_freeze_a_thread_that_holds_the_heap() {
        let dir = tmp("heap");
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "a_child_dumps_a_thread_that_allocates"])
            .env("ZENITH_TEST_TRACE", dir.join("t.dmp"))
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let until = Instant::now() + Duration::from_secs(60);
        while child.try_wait().unwrap().is_none() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = child.kill();
        assert!(child.wait().unwrap().success());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_signal_from_another_program_names_it_and_keeps_the_last_words() {
        use std::process::Command;
        if let Some(dir) = std::env::var_os("ZENITH_KILLED_CHILD") {
            imp::install(Path::new(&dir)).unwrap();
            // prosto do deskryptora: makra w teście zatrzymuje jego własne przechwytywanie
            let _ = std::io::Write::write_all(&mut std::io::stderr(), b"adapter lost\n");
            let _ = Command::new("sh")
                .args(["-c", "kill -ABRT $PPID; sleep 1"])
                .status();
            unreachable!();
        }
        let dir = tmp("killed");
        let out = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "crash::tests::a_signal_from_another_program_names_it_and_keeps_the_last_words",
            ])
            .env("ZENITH_KILLED_CHILD", &dir)
            .output()
            .unwrap();
        assert!(!out.status.success());
        let said = take_child(&dir, None, 7).unwrap();
        assert!(said.starts_with("signal 6 at "), "{said}");
        assert!(
            said.contains("sent by sh") && said.ends_with("adapter lost"),
            "{said}"
        );
        assert!(said.contains(", thread ") && said.contains(" < "), "{said}");
    }

    /// Prawdziwa awaria w procesie potomnym: filtr ma zostawić opis i zrzut, zanim system zamknie proces.
    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn a_real_crash_leaves_a_summary_and_on_windows_a_dump() {
        if let Some(dir) = std::env::var_os("ZENITH_CRASH_CHILD") {
            // SAFETY: SetErrorMode zmienia tylko flagę procesu potomnego testu
            #[cfg(windows)]
            unsafe {
                // bez okna „program przestał działać” na pulpicie
                windows_sys::Win32::System::Diagnostics::Debug::SetErrorMode(0x0002);
            }
            imp::install(Path::new(&dir)).unwrap();
            // SAFETY: celowo żaden: zapis pod 0x10 ma wywołać prawdziwą awarię procesu potomnego testu
            unsafe { std::ptr::without_provenance_mut::<u8>(0x10).write_volatile(1) };
            unreachable!();
        }
        let dir = tmp("child");
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "crash::tests::a_real_crash_leaves_a_summary_and_on_windows_a_dump",
            ])
            .env("ZENITH_CRASH_CHILD", &dir)
            .output()
            .unwrap();
        assert!(!out.status.success());
        let summary = std::fs::read_to_string(dir.join(SUMMARY)).unwrap();
        if cfg!(windows) {
            assert!(
                summary.starts_with("native exception 0xC0000005 at "),
                "{summary}"
            );
            assert!(summary.contains("writing 0x10"), "{summary}");
            let dump = std::fs::read(dir.join(DUMP)).unwrap();
            assert_eq!(&dump[..4], b"MDMP");
        } else {
            assert!(summary.starts_with("signal 11 at "), "{summary}");
            assert!(summary.contains("address 0x10"), "{summary}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
