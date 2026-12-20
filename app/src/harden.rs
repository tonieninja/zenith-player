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

#[cfg(not(windows))]
pub fn start() {}
