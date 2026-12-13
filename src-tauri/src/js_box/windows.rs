//! AppContainer w odmianie LPAC: brak plików użytkownika, sieci, DPAPI, nowych procesów i wykonywalnej pamięci.

use std::ffi::{c_void, OsStr};
use std::fs::File;
use std::mem::{size_of, size_of_val, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT};
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeleteAppContainerProfile,
};
use windows_sys::Win32::Security::{FreeSid, PSID, SECURITY_CAPABILITIES};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::*;

const NO_CHILDREN: u32 = 1;
// PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY, którego nie ma w windows-sys; 1 robi z AppContainera LPAC
const ALL_PACKAGES_POLICY: u32 = 0x2000F;
const LESS_PRIVILEGED: u32 = 1;
// bez obcych haków, bez kodu tworzonego w locie, bez bibliotek o niskim poziomie, System32 przed folderem programu
const MITIGATIONS: u64 = 1 << 32 | 1 << 36 | 1 << 56 | 1 << 60;

pub struct Process(OwnedHandle);

impl Drop for Process {
    fn drop(&mut self) {
        unsafe { TerminateProcess(self.0.as_raw_handle(), 0) };
    }
}

/// Windows nie zna AppContainera bez profilu, a po starcie procesu profil nie jest już potrzebny.
struct Profile {
    name: Vec<u16>,
    sid: PSID,
}

impl Profile {
    fn new() -> Result<Profile, String> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        // osobna nazwa to osobny kontener, więc wtyczki nie widzą też siebie nawzajem
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = wide(format!("Zenith.Script.{}.{n}", std::process::id()));
        let mut sid: PSID = null_mut();
        let p = name.as_ptr();
        let hr = unsafe { CreateAppContainerProfile(p, p, p, null(), 0, &mut sid) };
        if hr < 0 {
            return Err(format!("no app container: {hr:#010x}"));
        }
        Ok(Profile { name, sid })
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        unsafe {
            DeleteAppContainerProfile(self.name.as_ptr());
            FreeSid(self.sid);
        }
    }
}

/// Lista atrybutów trzyma wskaźniki, więc wartości muszą żyć do `CreateProcessW`.
struct Attributes(Vec<u8>);

impl Attributes {
    fn new(count: u32) -> Result<Attributes, String> {
        let mut size = 0;
        unsafe { InitializeProcThreadAttributeList(null_mut(), count, 0, &mut size) };
        let mut list = Attributes(vec![0; size]);
        let ok = unsafe { InitializeProcThreadAttributeList(list.ptr(), count, 0, &mut size) };
        check(ok).map(|_| list)
    }

    fn ptr(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.0.as_mut_ptr().cast::<c_void>()
    }

    fn set<T: ?Sized>(&mut self, what: u32, value: &T) -> Result<(), String> {
        let (at, size) = ((value as *const T).cast::<c_void>(), size_of_val(value));
        let list = self.ptr();
        check(unsafe {
            UpdateProcThreadAttribute(list, 0, what as usize, at, size, null_mut(), null())
        })
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe { DeleteProcThreadAttributeList(self.ptr()) };
    }
}

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

fn check(ok: i32) -> Result<(), String> {
    if ok != 0 {
        return Ok(());
    }
    Err(std::io::Error::last_os_error().to_string())
}

fn pipe() -> Result<(OwnedHandle, OwnedHandle), String> {
    let (mut read, mut write): (HANDLE, HANDLE) = (null_mut(), null_mut());
    check(unsafe { CreatePipe(&mut read, &mut write, null(), 0) })?;
    unsafe {
        Ok((
            OwnedHandle::from_raw_handle(read),
            OwnedHandle::from_raw_handle(write),
        ))
    }
}

pub fn start(must_lock: bool) -> Result<(File, File, Process), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    match spawn(&exe, &[super::FLAG], true) {
        Err(e) if !must_lock => {
            crate::diag::warn(format!("[js] no sandbox, plain process instead: {e}"));
            spawn(&exe, &[super::FLAG], false)
        }
        r => r,
    }
}

pub(super) fn spawn(
    exe: &std::path::Path,
    args: &[&str],
    boxed: bool,
) -> Result<(File, File, Process), String> {
    let (child_in, to) = pipe()?;
    let (from, child_out) = pipe()?;
    let handles = [child_in.as_raw_handle(), child_out.as_raw_handle()];
    for h in handles {
        check(unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) })?;
    }

    let profile = boxed.then(Profile::new).transpose()?;
    let capabilities = SECURITY_CAPABILITIES {
        AppContainerSid: profile.as_ref().map_or(null_mut(), |p| p.sid),
        Capabilities: null_mut(),
        CapabilityCount: 0,
        Reserved: 0,
    };
    let mut attributes = Attributes::new(5)?;
    attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &handles)?;
    if boxed {
        attributes.set(PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, &capabilities)?;
        attributes.set(ALL_PACKAGES_POLICY, &LESS_PRIVILEGED)?;
        attributes.set(PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, &NO_CHILDREN)?;
        attributes.set(PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, &MITIGATIONS)?;
    }

    let mut info: STARTUPINFOEXW = unsafe { zeroed() };
    info.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    info.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    info.StartupInfo.hStdInput = handles[0];
    info.StartupInfo.hStdOutput = handles[1];
    // na pulpit założony przez inny program AppContainer nie ma wstępu i user32 zabija proces przy starcie
    let mut desktop = wide("winsta0\\default");
    info.StartupInfo.lpDesktop = desktop.as_mut_ptr();
    info.lpAttributeList = attributes.ptr();
    let mut line = wide(format!("\"{}\" {}", exe.display(), args.join(" ")));
    // zmienne środowiskowe trzymają czasem hasła (proxy); AppContainer bez LOCALAPPDATA nie wystartuje
    let keep = |name: &str| format!("{name}={}", std::env::var(name).unwrap_or_default());
    let mut env = wide(keep("LOCALAPPDATA"));
    env.extend(wide(keep("SystemRoot")));
    env.push(0);
    let mut started: PROCESS_INFORMATION = unsafe { zeroed() };
    // DETACHED: zakaz nowych procesów blokuje conhost, bez którego program konsolowy nie wstanie
    let flags = EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | DETACHED_PROCESS;
    check(unsafe {
        CreateProcessW(
            wide(exe).as_ptr(),
            line.as_mut_ptr(),
            null(),
            null(),
            1,
            flags,
            env.as_ptr().cast(),
            null(),
            &info.StartupInfo,
            &mut started,
        )
    })?;
    let process = unsafe {
        drop(OwnedHandle::from_raw_handle(started.hThread));
        Process(OwnedHandle::from_raw_handle(started.hProcess))
    };
    Ok((File::from(to), File::from(from), process))
}

#[cfg(test)]
pub fn can_run_memory() -> bool {
    use windows_sys::Win32::System::Memory::*;
    let how = (MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    !unsafe { VirtualAlloc(null(), 4096, how.0, how.1) }.is_null()
}

/// Ograniczenia nadaje rodzic przy starcie procesu.
pub fn lock_down() -> bool {
    true
}
