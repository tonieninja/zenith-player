//! QuickJS w osobnym procesie bez plików, sieci i innych procesów. Wykonuje kod, którego nie pisaliśmy:
//! wtyczki użytkownika i skrypt odtwarzacza YouTube.

mod child;
#[cfg(windows)]
#[path = "windows.rs"]
mod system;
#[cfg(not(windows))]
#[path = "unix.rs"]
mod system;

use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::sync::mpsc::{sync_channel, Receiver};
use std::time::Duration;

pub const FLAG: &str = "--js-host";
const MAX_LINE: u64 = 64 << 20;
// zawieszony proces zabija rodzic; zapas ponad limit skryptu jest na start procesu przy obciążonym komputerze
const GRACE: Duration = Duration::from_secs(10);

#[derive(Serialize, Deserialize, Clone, Copy)]
pub struct Limits {
    pub memory: usize,
    pub stack: usize,
    /// Wszystkie wbudowane obiekty JS; bez tego nie ma `Proxy`, tablic typowanych i `WeakRef`.
    pub full: bool,
    /// Bez piaskownicy systemu ten kod się nie uruchomi.
    pub must_lock: bool,
}

#[derive(Serialize, Deserialize)]
enum Job<'a> {
    Eval(Cow<'a, str>, u64),
    Call(Cow<'a, str>, Vec<Cow<'a, str>>, u64),
}

type Answer = Result<Option<String>, String>;

#[derive(Serialize, Deserialize)]
enum Said {
    Native(String, Option<String>, Option<String>),
    Done(Answer),
}

/// Odpowiada skryptowi na `__native(op, a, b)`; działa w procesie aplikacji, więc tu sprawdza się uprawnienia.
pub type Native<'a> = &'a dyn Fn(&str, Option<String>, Option<String>) -> Answer;

pub struct Engine {
    to: Box<dyn Write + Send>,
    from: Receiver<Vec<u8>>,
    _process: Option<system::Process>,
}

fn send(to: &mut dyn Write, msg: &impl Serialize) -> Result<(), String> {
    // prosto do potoku: skrypt YouTube ma 2,5 MB, a jego kopia w pamięci liczy się do limitu okna
    let mut to = BufWriter::with_capacity(64 << 10, to);
    serde_json::to_writer(&mut to, msg)
        .map_err(std::io::Error::from)
        .and_then(|_| to.write_all(b"\n"))
        .and_then(|_| to.flush())
        .map_err(|e| format!("the script process is gone: {e}"))
}

fn read_line(from: &mut impl BufRead) -> Option<Vec<u8>> {
    let mut line = Vec::new();
    from.take(MAX_LINE).read_until(b'\n', &mut line).ok()?;
    line.ends_with(b"\n").then_some(line)
}

impl Engine {
    pub fn start(limits: Limits) -> Result<Engine, String> {
        if cfg!(test) {
            return Engine::in_thread(limits).map_err(|e| e.to_string())?;
        }
        let open = |boxed| -> Result<Engine, String> {
            let (to, from, process) = system::start(boxed)?;
            let mut engine = Engine::connect(limits, to, from, Some(process))?;
            // proces pada czasem dopiero po udanym starcie, np. gdy piaskownica nie da mu biblioteki
            engine.eval("1", 20_000, &no_native)?;
            Ok(engine)
        };
        match open(true) {
            Err(e) if cfg!(windows) && !limits.must_lock => {
                crate::diag::warn(format!("[js] no sandbox, plain process instead: {e}"));
                open(false)
            }
            r => r,
        }
    }

    // w testach `current_exe` to program testowy, więc ta sama rozmowa idzie z wątkiem
    fn in_thread(limits: Limits) -> std::io::Result<Result<Engine, String>> {
        let (child_in, to) = std::io::pipe()?;
        let (from, child_out) = std::io::pipe()?;
        std::thread::spawn(move || child::serve(BufReader::new(child_in), child_out, false));
        Ok(Engine::connect(limits, to, from, None))
    }

    fn connect(
        limits: Limits,
        to: impl Write + Send + 'static,
        from: impl Read + Send + 'static,
        process: Option<system::Process>,
    ) -> Result<Engine, String> {
        // ograniczona kolejka: przejęty proces nie zaleje pamięci aplikacji szybciej, niż ona czyta
        let (tx, rx) = sync_channel(4);
        std::thread::Builder::new()
            .name("js-host".into())
            .spawn(move || {
                let mut from = BufReader::new(from);
                while let Some(line) = read_line(&mut from) {
                    if tx.send(line).is_err() {
                        return;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        let mut engine = Engine {
            to: Box::new(to),
            from: rx,
            _process: process,
        };
        send(&mut engine.to, &limits)?;
        Ok(engine)
    }

    pub fn eval(&mut self, code: &str, ms: u64, native: Native) -> Answer {
        self.run(&Job::Eval(code.into(), ms), ms, native)
    }

    pub fn call(&mut self, name: &str, args: &[&str], ms: u64, native: Native) -> Answer {
        let args = args.iter().map(|a| Cow::Borrowed(*a)).collect();
        self.run(&Job::Call(name.into(), args, ms), ms, native)
    }

    fn run(&mut self, job: &Job, ms: u64, native: Native) -> Answer {
        send(&mut self.to, job)?;
        let until = std::time::Instant::now() + Duration::from_millis(ms) + GRACE;
        loop {
            // przejęty proces mógłby zasypywać pytaniami w nieskończoność, bo kolejka oddaje je i po czasie
            let left = until.checked_duration_since(std::time::Instant::now());
            let line = left
                .and_then(|left| self.from.recv_timeout(left).ok())
                .ok_or("the script process stopped answering")?;
            match serde_json::from_slice(&line).map_err(|e| e.to_string())? {
                Said::Native(op, a, b) => send(&mut self.to, &native(&op, a, b))?,
                Said::Done(answer) => return answer,
            }
        }
    }
}

/// Pierwsza rzecz w programie: proces ze skryptem nie dotyka profilu, okien ani ustawień.
pub fn run_child() -> bool {
    if std::env::args().nth(1).as_deref() != Some(FLAG) {
        return false;
    }
    child::serve(BufReader::new(std::io::stdin()), std::io::stdout(), true);
    true
}

pub fn no_native(_: &str, _: Option<String>, _: Option<String>) -> Answer {
    Err("not available".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        memory: 16 << 20,
        stack: 256 << 10,
        full: false,
        must_lock: true,
    };

    #[test]
    fn scripts_talk_to_the_app_only_through_native() {
        let mut js = Engine::start(LIMITS).unwrap();
        let twice = |op: &str, a: Option<String>, _: Option<String>| match op {
            "twice" => Ok(a.map(|a| format!("{a}{a}"))),
            _ => Err(format!("no {op}")),
        };
        let code = "globalThis.f = (a, b) => __native('twice', a) + b; 'ready'";
        assert_eq!(js.eval(code, 1000, &twice), Ok(Some("ready".into())));
        assert_eq!(
            js.call("f", &["ą\n", "c"], 1000, &twice),
            Ok(Some("ą\ną\nc".into()))
        );
        assert_eq!(js.eval("1", 1000, &twice), Ok(None));
        let caught = "try { __native('x') } catch (e) { e.message }";
        assert_eq!(js.eval(caught, 1000, &twice), Ok(Some("no x".into())));
        assert_eq!(
            js.eval("throw new Error('oops')", 1000, &twice),
            Err("oops".into())
        );
        assert!(js.eval("for (;;) {}", 100, &twice).is_err());
        assert!(js
            .eval("let a = []; for (;;) a.push('x'.repeat(1e5))", 5000, &twice)
            .is_err());
        assert_eq!(
            js.call("f", &["a", "b"], 1000, &twice),
            Ok(Some("aab".into()))
        );
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    mod sandbox {
        use super::super::{system, Read};

        /// Pliki, sieć, nowy proces, wykonywalna pamięć.
        fn reach() -> [bool; 4] {
            let exe = std::env::current_exe().unwrap_or_default();
            let net = std::panic::catch_unwind(|| std::net::UdpSocket::bind("127.0.0.1:0").is_ok());
            [
                std::fs::File::open(&exe).is_ok(),
                // bez winsocka std kończy się paniką
                net.unwrap_or(false),
                std::process::Command::new(&exe)
                    .arg("--list")
                    .output()
                    .is_ok(),
                system::can_run_memory(),
            ]
        }

        #[test]
        #[ignore = "started by the_sandbox_takes_everything_away"]
        fn probe() {
            assert!(system::lock_down());
            println!("reach {:?}", reach());
        }

        #[test]
        fn the_sandbox_takes_everything_away() {
            // macOS nie daje takiej pamięci żadnemu programowi bez osobnej zgody
            assert_eq!(reach(), [true, true, true, !cfg!(target_os = "macos")]);
            let exe = std::env::current_exe().unwrap();
            let args = [
                "js_box::tests::sandbox::probe",
                "--exact",
                "--ignored",
                "--nocapture",
            ];
            let (_to, mut from, _process) = system::spawn(&exe, &args, true).unwrap();
            let mut said = String::new();
            from.read_to_string(&mut said).unwrap();
            assert!(said.contains(&format!("reach {:?}", [false; 4])), "{said}");
        }

        #[cfg(all(windows, target_arch = "x86_64"))]
        #[test]
        fn a_32_bit_program_starts_in_the_sandbox() {
            let exe = std::path::Path::new(r"C:\Windows\SysWOW64\cmd.exe");
            let (_to, mut from, _process) =
                system::launch(exe, &["/c echo alive"], true, true).unwrap();
            let mut said = String::new();
            from.read_to_string(&mut said).unwrap();
            assert_eq!(said.trim(), "alive");
        }
    }
}
