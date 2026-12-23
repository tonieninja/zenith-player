// Pierwsze kroki procesu. Windows: biblioteki tylko z System32 i folderu programu, nigdy z bieżącego katalogu,
// PATH ani sieci.

/// Przed wczytaniem czegokolwiek po nazwie; system bez tych funkcji zostaje przy swoich zasadach.
#[cfg(windows)]
pub fn start() {
    use windows::Win32::System::LibraryLoader::{
        SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };
    use windows::Win32::System::Threading::{ProcessImageLoadPolicy, SetProcessMitigationPolicy};
    // NoRemoteImages, NoLowMandatoryLabelImages i PreferSystem32Images z PROCESS_MITIGATION_IMAGE_LOAD_POLICY
    let images: u32 = 0b111;
    // SAFETY: polityka to jeden DWORD, a jego rozmiar podany jest obok
    unsafe {
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
        let _ = SetProcessMitigationPolicy(ProcessImageLoadPolicy, (&raw const images).cast(), size_of::<u32>());
    }
}

/// Po włączeniu komputera program (ponad 100 MB) wczytywał się po 32 KB, a okno czekało na każdy kawałek.
#[cfg(windows)]
pub fn read_ahead() {
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Memory::{PrefetchVirtualMemory, WIN32_MEMORY_RANGE_ENTRY};
    use windows::Win32::System::Threading::GetCurrentProcess;
    std::thread::spawn(|| {
        // SAFETY: nagłówek PE własnego programu jest zawsze w pamięci; 0x3C to jego położenie, +80 to SizeOfImage
        unsafe {
            let Ok(exe) = GetModuleHandleW(None) else { return };
            let base = exe.0.cast::<u8>();
            let pe = base.add(0x3c).cast::<u32>().read_unaligned() as usize;
            let size = base.add(pe + 80).cast::<u32>().read_unaligned() as usize;
            let all = WIN32_MEMORY_RANGE_ENTRY { VirtualAddress: base.cast(), NumberOfBytes: size };
            let _ = PrefetchVirtualMemory(GetCurrentProcess(), &[all], 0);
        }
    });
}

/// Zrzut pamięci po awarii miałby w sobie ciasteczka konta, a system zostawia go w pliku; własny opis awarii zostaje.
#[cfg(unix)]
pub fn start() {
    let none = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: struktura żyje przez wywołanie, a limit wolno zawsze obniżyć
    unsafe { libc::setrlimit(libc::RLIMIT_CORE, &none) };
}
