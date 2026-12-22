use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

pub struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn start(_: bool) -> Result<(ChildStdin, ChildStdout, Process), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    spawn(&exe, &[super::FLAG], true)
}

pub(super) fn spawn(
    exe: &std::path::Path,
    args: &[&str],
    _: bool,
) -> Result<(ChildStdin, ChildStdout, Process), String> {
    let mut cmd = Command::new(exe);
    // zmienne środowiskowe trzymają czasem hasła (proxy); z AppImage potrzebna jest ścieżka bibliotek
    cmd.args(args).env_clear();
    for name in ["LD_LIBRARY_PATH", "TZ"] {
        if let Some(v) = std::env::var_os(name) {
            cmd.env(name, v);
        }
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let (Some(to), Some(from)) = (child.stdin.take(), child.stdout.take()) else {
        return Err("no pipes".into());
    };
    Ok((to, from, Process(child)))
}

#[cfg(all(test, target_os = "linux"))]
pub fn can_run_memory() -> bool {
    use libc::*;
    let (prot, flags) = (
        PROT_READ | PROT_WRITE | PROT_EXEC,
        MAP_PRIVATE | MAP_ANONYMOUS,
    );
    // SAFETY: anonimowe mapowanie pod adresem wybranym przez jądro nie dotyka istniejącej pamięci
    unsafe { mmap(std::ptr::null_mut(), 4096, prot, flags, -1, 0) != MAP_FAILED }
}

// QuickJS liczy bez kodu maszynowego, więc na macOS prawo do pamięci wykonywalnej nie ma znaczenia
#[cfg(all(test, target_os = "macos"))]
pub fn can_run_memory() -> bool {
    false
}

/// Gotowy profil „samo liczenie”: bez plików, sieci i nowych procesów; otwarte już potoki działają dalej.
#[cfg(target_os = "macos")]
pub fn lock_down() -> bool {
    use std::ffi::{c_char, c_int};
    #[allow(non_upper_case_globals)]
    extern "C" {
        static kSBXProfilePureComputation: c_char;
        fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
        fn tzset();
    }
    const SANDBOX_NAMED: u64 = 1;
    let mut error = std::ptr::null_mut();
    // SAFETY: nazwa profilu to stały napis z biblioteki systemu, a error to żywe miejsce na wskaźnik;
    // tzset czyta strefę czasową, zanim zniknie dostęp do dysku
    unsafe {
        tzset();
        sandbox_init(
            &raw const kSBXProfilePureComputation,
            SANDBOX_NAMED,
            &mut error,
        ) == 0
    }
}

/// Od tej chwili wolno tylko liczyć, brać zwykłą pamięć i używać już otwartych potoków.
#[cfg(target_os = "linux")]
pub fn lock_down() -> bool {
    use libc::*;
    // glibc czyta strefę czasową z dysku raz, przy pierwszym użyciu
    extern "C" {
        fn tzset();
    }
    let ok = |nr: c_long| [(BPF_JMP | BPF_JEQ | BPF_K, 0, 1, nr as u32), ALLOW];
    const ALLOW: (u32, u8, u8, u32) = (BPF_RET | BPF_K, 0, 0, SECCOMP_RET_ALLOW);
    const DENY: (u32, u8, u8, u32) = (BPF_RET | BPF_K, 0, 0, SECCOMP_RET_ERRNO | EPERM as u32);
    const KILL: (u32, u8, u8, u32) = (BPF_RET | BPF_K, 0, 0, SECCOMP_RET_KILL_PROCESS);
    const LOAD: u32 = BPF_LD | BPF_W | BPF_ABS;
    #[cfg(target_arch = "x86_64")]
    const ARCH: u32 = 0xC000_003E;
    #[cfg(target_arch = "aarch64")]
    const ARCH: u32 = 0xC000_00B7;
    // seccomp_data: numer wywołania pod 0, architektura pod 4, trzeci argument (prawa pamięci) pod 32
    let mut code = vec![
        (LOAD, 0, 0, 4),
        (BPF_JMP | BPF_JEQ | BPF_K, 1, 0, ARCH),
        KILL,
        (LOAD, 0, 0, 0),
    ];
    for nr in [
        SYS_read,
        SYS_write,
        SYS_close,
        SYS_futex,
        SYS_munmap,
        SYS_mremap,
        SYS_madvise,
        SYS_brk,
        SYS_rt_sigprocmask,
        SYS_rt_sigreturn,
        SYS_sigaltstack,
        SYS_clock_gettime,
        SYS_gettimeofday,
        SYS_getrandom,
        SYS_sched_yield,
        SYS_exit,
        SYS_exit_group,
    ] {
        code.extend(ok(nr));
    }
    for nr in [SYS_mmap, SYS_mprotect] {
        code.extend([
            (BPF_JMP | BPF_JEQ | BPF_K, 0, 4, nr as u32),
            (LOAD, 0, 0, 32),
            (BPF_JMP | BPF_JSET | BPF_K, 0, 1, PROT_EXEC as u32),
            DENY,
            ALLOW,
        ]);
    }
    code.push(DENY);
    let mut code: Vec<sock_filter> = code
        .into_iter()
        .map(|(code, jt, jf, k)| sock_filter {
            code: code as u16,
            jt,
            jf,
            k,
        })
        .collect();
    let program = sock_fprog {
        len: code.len() as u16,
        filter: code.as_mut_ptr(),
    };
    // SAFETY: tzset i prctl wymagają tylko braku równoległego setenv (proces skryptu go nie woła), a program
    // wskazuje na żywy code o len instrukcjach, który jądro kopiuje
    unsafe {
        tzset();
        prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0
            // TSYNC obejmuje też wątek główny, który tylko czeka, ale dzieli pamięć ze skryptem
            && syscall(
                SYS_seccomp,
                SECCOMP_SET_MODE_FILTER,
                SECCOMP_FILTER_FLAG_TSYNC,
                &program,
            ) == 0
    }
}
