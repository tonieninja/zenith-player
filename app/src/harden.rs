// ochrona przed podłożeniem programowi cudzej biblioteki DLL

#[cfg(windows)]
pub fn start() {
    use windows::Win32::System::LibraryLoader::{
        SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };
    use windows::Win32::System::Threading::{ProcessImageLoadPolicy, SetProcessMitigationPolicy};
    let images: u32 = 0b111;
    // SAFETY: polityka to jeden DWORD, a jego rozmiar podany jest obok
    unsafe {
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
        let _ = SetProcessMitigationPolicy(ProcessImageLoadPolicy, (&raw const images).cast(), size_of::<u32>());
    }
}

#[cfg(windows)]
pub fn read_ahead() {
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Memory::{PrefetchVirtualMemory, WIN32_MEMORY_RANGE_ENTRY};
    use windows::Win32::System::Threading::GetCurrentProcess;
    std::thread::spawn(|| {
        // SAFETY: nagłówek PE własnego programu jest zawsze w pamięci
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

#[cfg(unix)]
pub fn start() {
    let none = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: struktura żyje przez wywołanie, a limit wolno zawsze obniżyć
    unsafe { libc::setrlimit(libc::RLIMIT_CORE, &none) };
}
