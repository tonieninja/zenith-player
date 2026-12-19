// Jedna instancja bez Tauri: druga oddaje pierwszej argumenty i katalog roboczy, a sama kończy się od razu.
// Windows: nazwany potok w obrębie sesji użytkownika; Linux i macOS: gniazdo uniksowe w katalogu użytkownika.
use std::io::Read;

/// (argumenty, katalog roboczy) z drugiego uruchomienia.
pub type Handler = Box<dyn Fn(Vec<String>, String) + Send + 'static>;

/// Największa wiadomość: argumenty z kilkuset zaznaczonych plików mieszczą się z zapasem.
const MAX: u64 = 1 << 20;

fn encode() -> Vec<u8> {
    let args: Vec<String> = std::env::args().collect();
    let cwd = std::env::current_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    serde_json::to_vec(&(args, cwd)).unwrap_or_default()
}

fn decode(r: impl Read) -> Option<(Vec<String>, String)> {
    let mut buf = Vec::new();
    r.take(MAX).read_to_end(&mut buf).ok()?;
    serde_json::from_slice(&buf).ok()
}

/// Restart: nowy proces czeka (najwyżej 10 s), aż stary zwolni potok, inaczej oddałby mu argumenty i wyszedł.
pub fn wait_exit(pid: u32) {
    #[cfg(windows)]
    // SAFETY: uchwyt z OpenProcess sprawdzony na null i zamknięty raz, po czekaniu
    unsafe {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
        };
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !h.is_null() {
            WaitForSingleObject(h, 10_000);
            CloseHandle(h);
        }
    }
    #[cfg(not(windows))]
    for _ in 0..50 {
        let alive = std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !alive {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// true: ta instancja jest pierwsza i od teraz słucha; false: argumenty poszły do pierwszej, trzeba wyjść.
pub fn claim(id: &str, on_second: Handler) -> bool {
    imp::claim(id, on_second)
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_NO_DATA, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, OPEN_EXISTING,
        PIPE_ACCESS_INBOUND,
    };
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, WaitNamedPipeW,
        PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES,
        PIPE_WAIT,
    };
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;

    const GENERIC_WRITE: u32 = 0x4000_0000;

    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(Some(0))
            .collect()
    }

    // ten sam użytkownik może mieć dwie sesje (konsola i pulpit zdalny); każda ma swoją pierwszą instancję
    pub(super) fn pipe_name(id: &str) -> Vec<u16> {
        let mut session = 0u32;
        // SAFETY: wskaźnik na lokalną zmienną, identyfikator bieżącego procesu
        unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) };
        let user = std::env::var("USERNAME").unwrap_or_default();
        wide(&format!(r"\\.\pipe\{id}.{user}.{session}"))
    }

    pub(super) struct Handle(isize);
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: uchwyt z CreateNamedPipeW/CreateFileW, zamykany raz
            unsafe { CloseHandle(self.0 as _) };
        }
    }

    struct PipeIo<'a>(&'a Handle);
    impl Read for PipeIo<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let mut n = 0u32;
            let len = buf.len().min(u32::MAX as usize) as u32;
            // SAFETY: bufor żyje przez wywołanie, n wypełnia system
            let ok = unsafe {
                ReadFile(
                    self.0 .0 as _,
                    buf.as_mut_ptr(),
                    len,
                    &mut n,
                    std::ptr::null_mut(),
                )
            };
            // zerwany potok po wysłaniu całości to zwykły koniec wiadomości
            Ok(if ok == 0 { 0 } else { n as usize })
        }
    }

    pub(super) fn server(name: &[u16], first: bool) -> Option<Handle> {
        let flags = PIPE_ACCESS_INBOUND
            | if first {
                FILE_FLAG_FIRST_PIPE_INSTANCE
            } else {
                0
            };
        let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        // SAFETY: nazwa zakończona zerem, domyślne zabezpieczenia (zapis tylko dla właściciela i administratorów)
        let h = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                flags,
                mode,
                PIPE_UNLIMITED_INSTANCES,
                0,
                64 * 1024,
                0,
                std::ptr::null(),
            )
        };
        (h != INVALID_HANDLE_VALUE).then_some(Handle(h as isize))
    }

    pub(super) fn send(name: &[u16]) -> bool {
        let msg = encode();
        for _ in 0..50 {
            // SAFETY: nazwa zakończona zerem; uchwyt zamyka Handle
            let h = unsafe {
                CreateFileW(
                    name.as_ptr(),
                    GENERIC_WRITE,
                    0,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    0,
                    std::ptr::null_mut(),
                )
            };
            if h == INVALID_HANDLE_VALUE {
                // pierwsza instancja jest w połowie startu albo obsługuje inne uruchomienie
                // SAFETY: nazwa zakończona zerem
                unsafe { WaitNamedPipeW(name.as_ptr(), 100) };
                std::thread::sleep(std::time::Duration::from_millis(20));
                continue;
            }
            let h = Handle(h as isize);
            let mut n = 0u32;
            // SAFETY: bufor żyje przez wywołanie
            let ok = unsafe {
                WriteFile(
                    h.0 as _,
                    msg.as_ptr(),
                    msg.len() as u32,
                    &mut n,
                    std::ptr::null_mut(),
                )
            };
            return ok != 0;
        }
        false
    }

    /// Jedno połączenie na instancji serwera potoku; potem instancja jest wolna dla następnego.
    pub(super) fn receive(h: &Handle) -> Option<(Vec<String>, String)> {
        // SAFETY: uchwyt serwera potoku od wywołującego
        let ok = unsafe { ConnectNamedPipe(h.0 as _, std::ptr::null_mut()) } != 0 || {
            // SAFETY: bez warunków wstępnych
            let e = unsafe { GetLastError() };
            // NO_DATA: druga instancja zdążyła zapisać i wyjść przed tym wywołaniem, a jej dane czekają w buforze
            e == ERROR_PIPE_CONNECTED || e == ERROR_NO_DATA
        };
        let got = if ok { decode(PipeIo(h)) } else { None };
        // SAFETY: jak wyżej
        unsafe { DisconnectNamedPipe(h.0 as _) };
        got
    }

    pub fn claim(id: &str, on_second: Handler) -> bool {
        let name = pipe_name(id);
        let Some(first) = server(&name, true) else {
            // potok już jest: pierwsza instancja żyje; gdy nie odbiera, ta zostaje, żeby nie zgubić uruchomienia
            return !send(&name);
        };
        std::thread::Builder::new()
            .name("zenith-single".into())
            .spawn(move || {
                let mut pipe = Some(first);
                loop {
                    let Some(h) = pipe.take().or_else(|| server(&name, false)) else {
                        return;
                    };
                    if let Some((args, cwd)) = receive(&h) {
                        on_second(args, cwd);
                    }
                }
            })
            .is_ok()
    }
}

#[cfg(all(test, windows))]
mod pipe_tests {
    use super::imp::*;

    #[test]
    fn a_launch_that_wrote_and_left_before_the_listener_woke_still_arrives() {
        let name = pipe_name(&format!(
            "com.zenithplayer.test-early-{}",
            std::process::id()
        ));
        let h = server(&name, true).expect("potok");
        assert!(send(&name));
        let (args, _) = receive(&h).expect("argumenty");
        assert_eq!(args, std::env::args().collect::<Vec<_>>());
    }
}

#[cfg(unix)]
mod imp {
    use super::*;
    use std::io::Write;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;

    fn socket_path(id: &str) -> PathBuf {
        // katalog sesji jest tylko dla właściciela; bez niego katalog tymczasowy z numerem użytkownika
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        // SAFETY: getuid nie ma warunków wstępnych
        let uid = unsafe { libc::getuid() };
        dir.join(format!("{id}.{uid}.sock"))
    }

    fn send(path: &std::path::Path) -> bool {
        UnixStream::connect(path)
            .and_then(|mut s| s.write_all(&encode()))
            .is_ok()
    }

    pub fn claim(id: &str, on_second: Handler) -> bool {
        let path = socket_path(id);
        let listener = match UnixListener::bind(&path) {
            Ok(l) => l,
            Err(_) if send(&path) => return false,
            Err(_) => {
                // plik po procesie, który padł: nikt nie słucha, więc zajmujemy miejsce
                let _ = std::fs::remove_file(&path);
                match UnixListener::bind(&path) {
                    Ok(l) => l,
                    Err(_) => return true,
                }
            }
        };
        std::thread::Builder::new()
            .name("zenith-single".into())
            .spawn(move || {
                for s in listener.incoming().flatten() {
                    if let Some((args, cwd)) = decode(s) {
                        on_second(args, cwd);
                    }
                }
            })
            .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn the_second_claim_hands_its_arguments_to_the_first() {
        let id = format!("com.zenithplayer.test-single-{}", std::process::id());
        let (tx, rx) = mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        assert!(claim(
            &id,
            Box::new(move |args, cwd| tx.lock().unwrap().send((args, cwd)).unwrap())
        ));
        assert!(!claim(
            &id,
            Box::new(|_, _| panic!("druga instancja nie słucha"))
        ));
        let (args, cwd) = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("argumenty");
        assert_eq!(args, std::env::args().collect::<Vec<_>>());
        assert_eq!(cwd, std::env::current_dir().unwrap().to_string_lossy());
    }
}
