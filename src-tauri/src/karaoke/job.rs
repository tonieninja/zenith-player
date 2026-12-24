//! Separacja w osobnym procesie: crash ONNX Runtime albo brak pamięci kończy tylko jego, a odtwarzacz gra dalej.

use super::net::{by_id, half, split, write_floats, Model, Net, SR};
use super::runtime::{self, Engine};
use crate::audio_export::mp3_from_blocks;
use std::cell::RefCell;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::Duration;

const FLAG: &str = "--karaoke-job";
// WebGPU i ONNX Runtime piszą czasem na stdout, więc odpowiedzi procesu mają własny znacznik
const TAG: &str = "zk:";
/// Reszta dla następnej sieci zostaje surowa, bo MP3 po drodze psułby wynik.
pub const RAW: &str = "f32";
/// Karta z zawieszonym sterownikiem nie zgłasza błędu, tylko milczy; procesor liczy wolno, ale zawsze kończy.
const GPU_SILENT: Duration = Duration::from_secs(180);
/// Podkatalog awarii i nazwa procesu w dzienniku.
const NAME: &str = "karaoke";

/// Proces z wczytanym modelem; żyje między utworami jak dawniej sesja w wątku.
pub struct Worker {
    child: Child,
    to: ChildStdin,
    from: Receiver<String>,
    // miejsce na ślad awarii procesu
    trace: PathBuf,
    pub net: &'static Net,
    pub gpu: bool,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Worker {
    pub fn start(net: &'static Net, gpu: bool, stop: &dyn Fn() -> bool) -> Result<Worker, String> {
        let lib = runtime::lib().ok_or("no runtime")?;
        let model = runtime::model_path(net).ok_or("no model")?;
        let trace = crate::crash::child_dir(NAME)
            .or_else(|| Some(super::cache()?.join(NAME)))
            .ok_or("no cache dir")?;
        // ślad sprzed tygodnia nie może udawać powodu dzisiejszej awarii
        let _ = std::fs::remove_dir_all(&trace);
        let said = std::fs::create_dir_all(&trace)
            .and_then(|()| File::create(trace.join(crate::crash::CHILD_SAID)));
        let mut cmd = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
        cmd.arg(FLAG)
            .args([lib.as_os_str(), model.as_os_str()])
            .args([net.id, if gpu { "1" } else { "0" }])
            .arg(&trace)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(said.map_or_else(|_| Stdio::null(), Stdio::from));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // CREATE_NO_WINDOW, bo build debug ma konsolę, i niższy priorytet, żeby liczenie nie zacinało okna i dźwięku
            cmd.creation_flags(0x0800_0000 | 0x0000_4000);
        }
        let mut child = cmd.spawn().map_err(|e| format!("worker: {e}"))?;
        let (Some(to), Some(out)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            return Err("worker: no pipes".into());
        };
        let mut w = Worker {
            child,
            to,
            from: lines(out),
            trace,
            net,
            gpu,
        };
        match w.line(stop)?.split_once(' ') {
            Some(("gpu", on)) => w.gpu = on == "1",
            Some(("e", e)) => return Err(e.to_string()),
            _ => return Err("worker: bad answer".into()),
        }
        Ok(w)
    }

    /// Liczy jeden utwór: próbki z pierwszego pliku, podkład do drugiego, wokal do trzeciego.
    pub fn run(
        &mut self,
        paths: &[&Path; 3],
        progress: &dyn Fn(f32),
        stop: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        let line = paths.map(|p| p.to_string_lossy().into_owned()).join("\t");
        if line.contains('\n')
            || paths
                .iter()
                .any(|p| p.to_str().is_none_or(|s| s.contains('\t')))
        {
            return Err("unsupported cache path".into());
        }
        if writeln!(self.to, "{line}")
            .and_then(|_| self.to.flush())
            .is_err()
        {
            return Err(self.died());
        }
        loop {
            // karta odpowiada częściej, niż `line` pyta o przerwanie, więc wyłączone karaoke liczyłoby do końca
            if stop() {
                return Err("cancelled".into());
            }
            let l = self.line(stop)?;
            match l.split_once(' ').unwrap_or((&l, "")) {
                ("p", v) => progress(v.parse().unwrap_or(0.0)),
                ("ok", _) => return Ok(()),
                ("e", e) => return Err(e.to_string()),
                _ => return Err("worker: bad answer".into()),
            }
        }
    }

    fn line(&mut self, stop: &dyn Fn() -> bool) -> Result<String, String> {
        let limit = if self.gpu { GPU_SILENT } else { Duration::MAX };
        match next_line(&self.from, stop, limit) {
            Some(r) => r,
            None => Err(self.died()),
        }
    }

    // „model”, żeby utwór z karty poszedł jeszcze raz na procesorze, jak przy błędzie sesji w wątku
    fn died(&mut self) -> String {
        let how = self.child.wait().map_or("gone".into(), |s| s.to_string());
        let said = crate::crash::child_died(&self.trace, &how);
        let said = said.map_or(String::new(), |s| format!(": {s}"));
        format!("model: the karaoke process stopped ({how}){said}")
    }
}

/// None, gdy proces zamknął wyjście, czyli padł.
fn next_line(
    from: &Receiver<String>,
    stop: &dyn Fn() -> bool,
    limit: Duration,
) -> Option<Result<String, String>> {
    let start = std::time::Instant::now();
    loop {
        match from.recv_timeout(Duration::from_millis(250)) {
            Ok(l) => return Some(Ok(l)),
            Err(RecvTimeoutError::Timeout) if stop() => return Some(Err("cancelled".into())),
            Err(RecvTimeoutError::Timeout) if start.elapsed() > limit => {
                return Some(Err("model: the graphics card stopped answering".into()))
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return None,
        }
    }
}

fn lines(out: impl Read + Send + 'static) -> Receiver<String> {
    let (tx, rx) = channel();
    let _ = std::thread::Builder::new()
        .name("karaoke-pipe".into())
        .spawn(move || {
            for line in BufReader::new(out).lines() {
                let Ok(line) = line else { return };
                let Some(ours) = line.strip_prefix(TAG) else {
                    continue;
                };
                if tx.send(ours.to_string()).is_err() {
                    return;
                }
            }
        });
    rx
}

/// Próbki utworu prosto na dysk, bo pięć minut w pamięci okna to ponad 100 MB.
pub fn decode_to(url: &str, to: &Path, secs: u32, stop: &dyn Fn() -> bool) -> Result<(), String> {
    let f = File::create(to).map_err(|e| e.to_string())?;
    let mut f = BufWriter::with_capacity(1 << 18, f);
    crate::native_audio::pcm(url, SR, secs, stop, &mut |v| write_floats(&mut f, v))?;
    f.flush().map_err(|e| e.to_string())
}

/// Karta oddaje pierwszeństwo pulpitowi i oknom, bo liczenie zajmuje ją w całości i animacje gubiły klatki.
#[cfg(windows)]
fn yield_the_card() -> bool {
    #[link(name = "gdi32")]
    extern "system" {
        fn D3DKMTSetProcessSchedulingPriorityClass(process: isize, class: i32) -> i32;
    }
    const THIS_PROCESS: isize = -1;
    const BELOW_NORMAL: i32 = 1;
    // SAFETY: dwie liczby bez wskaźników, a -1 to stały uchwyt własnego procesu
    unsafe { D3DKMTSetProcessSchedulingPriorityClass(THIS_PROCESS, BELOW_NORMAL) == 0 }
}

/// Po pierwszym kawałku wagi sieci i kompilator shaderów są już na karcie, a w RAM nikt ich więcej nie czyta.
#[cfg(windows)]
fn page_out() {
    #[link(name = "kernel32")]
    extern "system" {
        fn SetProcessWorkingSetSize(process: isize, min: usize, max: usize) -> i32;
    }
    // SAFETY: -1 to stały uchwyt własnego procesu, a para (-1, -1) tylko opróżnia zestaw roboczy
    unsafe { SetProcessWorkingSetSize(-1, usize::MAX, usize::MAX) };
}

/// Wejście procesu potomnego; zwraca false w zwykłym starcie aplikacji.
pub fn run_child() -> bool {
    let a: Vec<String> = std::env::args().collect();
    if a.get(1).map(String::as_str) != Some(FLAG) {
        return false;
    }
    crate::harden::no_children();
    #[cfg(windows)]
    yield_the_card();
    if let Some(dir) = a.get(6) {
        crate::crash::init_child(Path::new(dir));
    }
    let (tx, jobs) = channel();
    // koniec stdin to zamknięte okno; pętla niżej zauważyłaby go dopiero po skończonym utworze
    std::thread::spawn(move || {
        let _ = std::io::stdin()
            .lines()
            .map_while(Result::ok)
            .try_for_each(|l| tx.send(l));
        std::process::exit(0);
    });
    let mut out = std::io::stdout().lock();
    let r = (|| {
        let [lib, model, id, gpu] = a.get(2..6).ok_or("bad arguments")? else {
            return Err("bad arguments".to_string());
        };
        let net = by_id(id).ok_or("unknown model")?;
        let mut e = Engine::open_at(Path::new(lib), Path::new(model), net, gpu == "1")?;
        writeln!(out, "{TAG}gpu {}", u8::from(e.gpu)).map_err(|e| e.to_string())?;
        out.flush().map_err(|e| e.to_string())?;
        #[cfg(windows)]
        let mut first = e.gpu;
        let mut model = |x: Vec<f32>| {
            let y = e.infer(x).map_err(|e| format!("model: {e}"));
            #[cfg(windows)]
            if std::mem::take(&mut first) {
                page_out();
            }
            y
        };
        serve(jobs, &mut out, net, &mut model)
    })();
    if let Err(e) = r {
        let _ = writeln!(out, "{TAG}e {e}");
    }
    true
}

fn serve(
    jobs: impl IntoIterator<Item = String>,
    out: &mut impl Write,
    net: &Net,
    model: &mut Model<'_>,
) -> Result<(), String> {
    let out = RefCell::new(out);
    for line in jobs {
        let p: Vec<PathBuf> = line.split('\t').map(PathBuf::from).collect();
        let [src, back, voc] = p.as_slice() else {
            return Err("bad job".into());
        };
        let progress = |v: f32| {
            let mut o = out.borrow_mut();
            let _ = writeln!(o, "{TAG}p {v}").and_then(|_| o.flush());
        };
        let r = one(net, src, back, voc, model, &progress);
        let mut o = out.borrow_mut();
        match r {
            Ok(()) => writeln!(o, "{TAG}ok"),
            Err(e) => writeln!(o, "{TAG}e {e}"),
        }
        .and_then(|_| o.flush())
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn one(
    net: &Net,
    src: &Path,
    back: &Path,
    voc: &Path,
    model: &mut Model<'_>,
    progress: &dyn Fn(f32),
) -> Result<(), String> {
    let r = halves(net, src, back, voc, model, progress);
    let _ = std::fs::remove_file(given(src));
    r
}

/// Wynik sieci czeka obok utworu; „part” każe go skasować przy starcie, gdy proces zginie w trakcie.
pub fn given(src: &Path) -> PathBuf {
    src.with_extension("given.part")
}

fn halves(
    net: &Net,
    src: &Path,
    back: &Path,
    voc: &Path,
    model: &mut Model<'_>,
    progress: &dyn Fn(f32),
) -> Result<(), String> {
    let e = |e: std::io::Error| e.to_string();
    let given = given(src);
    let n = src.metadata().map_err(e)?.len() / 8;
    let mut song = File::open(src).map_err(e)?;
    let mut to = BufWriter::new(File::create(&given).map_err(e)?);
    let peak = split(
        net,
        &mut song,
        n as usize,
        &mut to,
        model,
        progress,
        &|| false,
    )?;
    to.flush().map_err(e)?;
    let blocks = |vocals: bool| {
        let (song, given) = (File::open(src).map_err(e)?, File::open(&given).map_err(e)?);
        Ok::<_, String>(half(net, song, given, vocals, peak))
    };
    // dwa wątki, bo zapis obu plików po kolei trwał dłużej niż samo liczenie na karcie
    std::thread::scope(|s| {
        let v = s.spawn(|| mp3_from_blocks(blocks(true)?, SR, voc));
        match back.extension().is_some_and(|x| x == RAW) {
            true => {
                let mut f = BufWriter::new(File::create(back).map_err(e)?);
                blocks(false)?.try_for_each(|b| write_floats(&mut f, &b?))?;
                f.flush().map_err(e)?;
            }
            false => mp3_from_blocks(blocks(false)?, SR, back)?,
        }
        v.join().map_err(|_| "crashed".to_string())?
    })
}

#[cfg(test)]
mod tests {
    use super::super::net::NETS;
    use super::*;

    #[test]
    fn a_card_that_went_silent_ends_with_an_error_that_moves_the_song_to_the_processor() {
        let (tx, rx) = channel();
        let limit = Duration::from_millis(300);
        let e = next_line(&rx, &|| false, limit).unwrap().unwrap_err();
        assert!(e.starts_with("model"), "{e}");
        let e = next_line(&rx, &|| true, limit).unwrap().unwrap_err();
        assert_eq!(e, "cancelled");
        tx.send("p 0.5".into()).unwrap();
        assert_eq!(next_line(&rx, &|| false, limit), Some(Ok("p 0.5".into())));
        drop(tx);
        assert_eq!(next_line(&rx, &|| false, limit), None);
    }

    #[cfg(windows)]
    #[test]
    fn windows_lets_the_worker_step_back_on_the_card() {
        assert!(yield_the_card());
    }

    #[test]
    fn the_worker_answers_progress_then_ok_and_writes_both_files() {
        let dir = std::env::temp_dir().join(format!("zenith-kjob-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("a.in.part");
        let tone = super::super::net::tests::sine(3.0, 220.0);
        write_floats(&mut File::create(&src).unwrap(), &tone).unwrap();
        let (back, voc) = (dir.join("a.part"), dir.join("a.voc.part"));
        let job = format!("{}\t{}\t{}", src.display(), back.display(), voc.display());
        let mut out = Vec::new();
        serve([job], &mut out, &NETS[0], &mut |x| Ok(x)).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(
            text.starts_with("zk:p ") && text.ends_with("zk:ok\n"),
            "{text}"
        );
        let noisy = format!("[WebGPU] adapter\n{text}");
        let got: Vec<String> = lines(std::io::Cursor::new(noisy.into_bytes()))
            .iter()
            .collect();
        assert_eq!(got.last().map(String::as_str), Some("ok"));
        assert!(got.iter().all(|l| !l.contains("WebGPU")));
        assert!(back.metadata().unwrap().len() > 1000 && voc.metadata().unwrap().len() > 1000);
        assert!(!given(&src).exists());

        let mut out = Vec::new();
        let bad = format!(
            "{}\t{}\t{}",
            dir.join("none").display(),
            back.display(),
            voc.display()
        );
        serve([bad], &mut out, &NETS[0], &mut |x| Ok(x)).unwrap();
        assert!(String::from_utf8(out).unwrap().starts_with("zk:e "));
        assert!(serve(
            ["one path only".to_string()],
            &mut Vec::new(),
            &NETS[0],
            &mut |x| Ok(x)
        )
        .is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
