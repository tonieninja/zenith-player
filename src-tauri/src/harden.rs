//! Ograniczenie dla procesów pomocniczych, które same nigdy nie uruchamiają programów.

/// Od tej chwili proces nie założy następnego. Błąd pomijamy: to dodatkowa warstwa, a nie warunek działania.
#[cfg(windows)]
pub fn no_children() {
    use windows_sys::Win32::System::Threading::{
        ProcessChildProcessPolicy, SetProcessMitigationPolicy,
    };
    // NoChildProcessCreation z PROCESS_MITIGATION_CHILD_PROCESS_POLICY
    let policy: u32 = 1;
    // SAFETY: polityka to jeden DWORD, a jego rozmiar podany jest obok
    unsafe { SetProcessMitigationPolicy(ProcessChildProcessPolicy, (&raw const policy).cast(), 4) };
}

#[cfg(target_os = "linux")]
pub fn no_children() {
    use libc::*;
    #[cfg(target_arch = "x86_64")]
    const ARCH: u32 = 0xC000_003E;
    #[cfg(target_arch = "aarch64")]
    const ARCH: u32 = 0xC000_00B7;
    let op = |code: u32, jt: u8, jf: u8, k: u32| sock_filter {
        code: code as u16,
        jt,
        jf,
        k,
    };
    let (load, is) = (BPF_LD | BPF_W | BPF_ABS, BPF_JMP | BPF_JEQ | BPF_K);
    // seccomp_data: numer wywołania pod 0, architektura pod 4; obca architektura ma inne numery, więc też odpada
    let mut code = [
        op(load, 0, 0, 4),
        op(is, 0, 3, ARCH),
        op(load, 0, 0, 0),
        op(is, 1, 0, SYS_execve as u32),
        op(is, 0, 1, SYS_execveat as u32),
        op(BPF_RET | BPF_K, 0, 0, SECCOMP_RET_ERRNO | EPERM as u32),
        op(BPF_RET | BPF_K, 0, 0, SECCOMP_RET_ALLOW),
    ];
    let program = sock_fprog {
        len: code.len() as u16,
        filter: code.as_mut_ptr(),
    };
    // SAFETY: program wskazuje na żywy code o len instrukcjach, który jądro kopiuje
    unsafe {
        prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0);
        syscall(SYS_seccomp, SECCOMP_SET_MODE_FILTER, 0, &program);
    }
}

#[cfg(target_os = "macos")]
pub fn no_children() {
    use std::ffi::{c_char, c_int};
    extern "C" {
        fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
    }
    let rules = c"(version 1)(allow default)(deny process-fork)(deny process-exec)";
    let mut error = std::ptr::null_mut();
    // SAFETY: reguły kończą się zerem, a error to żywe miejsce na wskaźnik
    unsafe { sandbox_init(rules.as_ptr(), 0, &mut error) };
}

#[cfg(test)]
mod tests {
    fn starts_another() -> bool {
        let exe = std::env::current_exe().unwrap();
        let out = std::process::Command::new(exe).arg("--list").output();
        out.is_ok()
    }

    #[test]
    #[ignore = "started by a_locked_process_cannot_start_another"]
    fn probe() {
        super::no_children();
        println!("starts another: {}", starts_another());
    }

    #[test]
    fn a_locked_process_cannot_start_another() {
        assert!(starts_another());
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "harden::tests::probe",
                "--exact",
                "--ignored",
                "--nocapture",
            ])
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(said.contains("starts another: false"), "{said}");
    }
}
