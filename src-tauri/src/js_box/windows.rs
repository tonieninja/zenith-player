//! AppContainer w odmianie LPAC: brak plików użytkownika, sieci, DPAPI, nowych procesów i wykonywalnej pamięci.

use std::ffi::{c_void, OsStr};
use std::fs::File;
use std::marker::PhantomData;
use std::mem::{size_of, size_of_val, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT};
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeleteAppContainerProfile,
};
use windows_sys::Win32::Security::{FreeSid, PSID, SECURITY_CAPABILITIES, SID_AND_ATTRIBUTES};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::*;

const NO_CHILDREN: u32 = 1;
// PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY, którego nie ma w windows-sys; 1 robi z AppContainera LPAC
const ALL_PACKAGES_POLICY: u32 = 0x2000F;
const LESS_PRIVILEGED: u32 = 1;
// bez obcych haków, bez kodu tworzonego w locie, bez bibliotek o niskim poziomie, System32 przed folderem programu
const MITIGATIONS: u64 = 1 << 32 | 1 << 36 | 1 << 56 | 1 << 60;

// SID prawa registryRead (S-1-15-3-1024-…): Windows czyta z rejestru nazwę biblioteki, która uruchamia
// 32-bitowe programy, i bez tego prawa kończy je w LPAC kodem 0xC0000135
static REGISTRY_READ: [u32; 12] = [
    0x0A01,
    0x0F00_0000,
    3,
    1024,
    1065365936,
    1281604716,
    3511738428,
    1654721687,
    432734479,
    3232135806,
    4053264122,
    3456934681,
];

pub struct Process(OwnedHandle);

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: self.0 posiada ważny uchwyt procesu, zamykany dopiero po tym wywołaniu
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
        // SAFETY: nazwa w name kończy się zerem i żyje przez wywołanie; sid zwalnia Drop tylko, gdy profil powstał
        let hr = unsafe { CreateAppContainerProfile(p, p, p, null(), 0, &mut sid) };
        if hr < 0 {
            return Err(format!("no app container: {hr:#010x}"));
        }
        Ok(Profile { name, sid })
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        // SAFETY: profil i sid dał udany CreateAppContainerProfile, a Drop biegnie raz, więc zwalniamy je raz
        unsafe {
            DeleteAppContainerProfile(self.name.as_ptr());
            FreeSid(self.sid);
        }
    }
}

/// Lista atrybutów trzyma wskaźniki, więc `'a` wiąże ją z wartościami, które muszą żyć do `CreateProcessW`.
struct Attributes<'a>(Vec<u8>, PhantomData<&'a ()>);

impl<'a> Attributes<'a> {
    fn new(count: u32) -> Result<Attributes<'a>, String> {
        let mut size = 0;
        // SAFETY: pusty wskaźnik listy to udokumentowane pytanie o rozmiar, a size to zwykłe miejsce na wynik
        unsafe { InitializeProcThreadAttributeList(null_mut(), count, 0, &mut size) };
        let mut buf = vec![0u8; size];
        // SAFETY: bufor ma rozmiar podany wyżej dla tego samego count, a HeapAlloc pod Vec wyrównuje go do 16 B
        let ok = unsafe {
            InitializeProcThreadAttributeList(buf.as_mut_ptr().cast(), count, 0, &mut size)
        };
        // Drop woła DeleteProcThreadAttributeList, więc w Attributes trafia tylko zainicjowana lista
        check(ok).map(|_| Attributes(buf, PhantomData))
    }

    fn ptr(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.0.as_mut_ptr().cast::<c_void>()
    }

    fn set<T: ?Sized>(&mut self, what: u32, value: &'a T) -> Result<(), String> {
        let (at, size) = ((value as *const T).cast::<c_void>(), size_of_val(value));
        let list = self.ptr();
        // SAFETY: lista jest zainicjowana, value ma size bajtów i przez 'a żyje dłużej niż lista
        check(unsafe {
            UpdateProcThreadAttribute(list, 0, what as usize, at, size, null_mut(), null())
        })
    }
}

impl Drop for Attributes<'_> {
    fn drop(&mut self) {
        // SAFETY: bufor żyje, a Attributes powstaje tylko z listy, którą new() zainicjował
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
    // SAFETY: read i write to zwykłe miejsca na wynik, a brak SECURITY_ATTRIBUTES daje uchwyty bez dziedziczenia
    check(unsafe { CreatePipe(&mut read, &mut write, null(), 0) })?;
    // SAFETY: CreatePipe się udało, więc oba uchwyty są ważne i należą tylko do nas
    unsafe {
        Ok((
            OwnedHandle::from_raw_handle(read),
            OwnedHandle::from_raw_handle(write),
        ))
    }
}

pub fn start(boxed: bool) -> Result<(File, File, Process), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    spawn(&exe, &[super::FLAG], boxed)
}

pub(super) fn spawn(
    exe: &std::path::Path,
    args: &[&str],
    boxed: bool,
) -> Result<(File, File, Process), String> {
    launch(exe, args, boxed, cfg!(target_arch = "x86"))
}

pub(super) fn launch(
    exe: &std::path::Path,
    args: &[&str],
    boxed: bool,
    is_32_bit: bool,
) -> Result<(File, File, Process), String> {
    let (child_in, to) = pipe()?;
    let (from, child_out) = pipe()?;
    let handles = [child_in.as_raw_handle(), child_out.as_raw_handle()];
    for h in handles {
        // SAFETY: h pochodzi z child_in i child_out, które żyją do końca spawn
        check(unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) })?;
    }

    let profile = boxed.then(Profile::new).transpose()?;
    let mut registry = SID_AND_ATTRIBUTES {
        Sid: REGISTRY_READ.as_ptr().cast_mut().cast(),
        // SE_GROUP_ENABLED
        Attributes: 4,
    };
    let capabilities = SECURITY_CAPABILITIES {
        AppContainerSid: profile.as_ref().map_or(null_mut(), |p| p.sid),
        // przy zerze praw niepusty wskaźnik to dla CreateProcessW zły parametr (87)
        Capabilities: if is_32_bit { &mut registry } else { null_mut() },
        CapabilityCount: is_32_bit.into(),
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

    // SAFETY: STARTUPINFOEXW to struktura C z liczb i wskaźników, dla której same zera są poprawne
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
    // SAFETY: PROCESS_INFORMATION to struktura C z uchwytów i liczb, dla której same zera są poprawne
    let mut started: PROCESS_INFORMATION = unsafe { zeroed() };
    // DETACHED: zakaz nowych procesów blokuje conhost, bez którego program konsolowy nie wstanie
    let flags = EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | DETACHED_PROCESS;
    // SAFETY: napisy kończą się zerem (env dwoma) i żyją przez wywołanie, a lista atrybutów i wpisane do niej
    // handles, capabilities i profil żyją do końca spawn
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
    // SAFETY: CreateProcessW się udało, więc oba uchwyty są ważne i nikt poza nami ich nie zamknie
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
    // SAFETY: nowa rezerwacja pod adresem wybranym przez system nie dotyka istniejącej pamięci
    !unsafe { VirtualAlloc(null(), 4096, how.0, how.1) }.is_null()
}

/// Ograniczenia nadaje rodzic przy starcie procesu.
pub fn lock_down() -> bool {
    true
}
