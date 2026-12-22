// Pierwsze kroki procesu: biblioteki tylko z System32 i folderu programu, nigdy z bieżącego katalogu, PATH ani sieci.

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

#[cfg(not(windows))]
pub fn start() {}
